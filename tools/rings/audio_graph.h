// Prepared audio plans. Control owns storage; one callback owns DSP and ramps.
#ifndef GR1_AUDIO_GRAPH_H_
#define GR1_AUDIO_GRAPH_H_
#include <atomic>
#include "../dsp/matrix.h"
#include "stmlib/utils/random.h"
#include <memory>
#include <vector>
#include <map>
#include <set>

struct GraphNodeConfig {
  uint32_t id, kind; // 1 Resonate, 2 Breathe, 3 Bands, 4 Grime, 5 NumberZ, 6 Delay, 7 Reverb
  float sound[11];
  gr1::PostSettings post;
  float depths[7][8];
  uint32_t trigger_mask;
  float envelope_depths[7];
};
struct GraphRouteConfig { uint32_t source, source_port, destination, destination_port; float gain; };
static_assert(sizeof(GraphNodeConfig)==464 && sizeof(GraphRouteConfig)==20,"Graph descriptor ABI");
static_assert(std::atomic<uint32_t>::is_always_lock_free,"Graph counters must be lock free");
static std::atomic<uint32_t> graph_resources{0}, graph_plans{0}, graph_retirements{0};
struct GraphResource {
  GraphResource() {++graph_resources;}
  ~GraphResource() {--graph_resources;}
  uint32_t id, kind;
  size_t references=0;
  std::unique_ptr<gr1_rings::Path> path;
  std::unique_ptr<gr1::NumberZStage> numberz;
  float enabled_fade=0.f;
  uint32_t random=0x21;
  std::atomic<uint32_t> consumed{0};
  bool Init(uint32_t identity, uint32_t type) {
    id=identity; kind=type;
    if(kind==1 && id!=1) {
      path.reset(new(std::nothrow) gr1_rings::Path);
      if(!path || !path->Init(44100,0,1,false)) return false;
    }
    if(kind==5 && id!=6) {
      numberz.reset(new(std::nothrow) gr1::NumberZStage);
      if(!numberz || !numberz->Init()) return false;
    }
    return true;
  }
};
// Copies/releases occur only while preparing or reclaiming plans on control.
// Avoid newer libstdc++ shared_ptr helpers absent from the retained device OS.
class GraphResourceRef {
 public:
  GraphResourceRef() = default;
  explicit GraphResourceRef(GraphResource* value):value_(value) {if(value_) ++value_->references;}
  GraphResourceRef(const GraphResourceRef& other):GraphResourceRef(other.value_) {}
  GraphResourceRef(GraphResourceRef&& other) noexcept:value_(other.value_) {other.value_=nullptr;}
  GraphResourceRef& operator=(const GraphResourceRef& other) {if(this!=&other){GraphResourceRef copy(other);Swap(copy);}return *this;}
  GraphResourceRef& operator=(GraphResourceRef&& other) noexcept {Swap(other);return *this;}
  ~GraphResourceRef() {if(value_ && --value_->references==0) delete value_;}
  GraphResource* get() const {return value_;}
  GraphResource* operator->() const {return value_;}
  explicit operator bool() const {return value_!=nullptr;}
 private:
  void Swap(GraphResourceRef& other) noexcept {auto* value=value_;value_=other.value_;other.value_=value;}
  GraphResource* value_=nullptr;
};
struct GraphPlan {
  GraphPlan() {++graph_plans;}
  ~GraphPlan() {--graph_plans;}
  struct Node {
    GraphNodeConfig config;
    GraphResourceRef resource;
    size_t in, out;
    bool wanted;
    bool dirty=true;
    bool cleared=false;
    bool cv_modulated=false;
    bool env_modulated=false;
    float effective[7]={};
  };
  struct Cell : gr1_dsp::GainRamp {
    GraphRouteConfig key;
    size_t source, destination, prior=SIZE_MAX;
  };
  Params params;
  bool enabled;
  bool replaces_processors=false;
  bool uses_shared_post=false;
  std::vector<Node> nodes;
  std::vector<Cell> cells;
  std::vector<float> sources, destinations;
  std::vector<size_t> source_prior;
  std::vector<uint8_t> reachable, final_reachable;
  uint32_t settling=882;
  size_t envelope_left=SIZE_MAX,envelope_right=SIZE_MAX;
  uint32_t envelope_status=1;
  static bool Same(const GraphRouteConfig& a,const GraphRouteConfig& b) {
    return a.source==b.source && a.source_port==b.source_port &&
      a.destination==b.destination && a.destination_port==b.destination_port;
  }
  size_t Source(uint32_t id,uint32_t port) const {
    if(id==0) return port<2?port:SIZE_MAX;
    for(const auto& n:nodes) if(n.config.id==id && port<(n.config.kind==1?4u:2u)) return n.out+port;
    return SIZE_MAX;
  }
  size_t Destination(uint32_t id,uint32_t port) const {
    if(port>1) return SIZE_MAX;
    if(id==0) return port;
    for(const auto& n:nodes) if(n.config.id==id) return n.in+port;
    return SIZE_MAX;
  }
  // Executed only on control. Inheritance maps contain indices, never live state.
  bool Prepare(const Params& cfg, bool on, const GraphNodeConfig* configs,size_t count,
               const GraphRouteConfig* routes,size_t route_count,const GraphPlan* prior) {
    params=cfg; enabled=on;
    std::set<uint32_t> ids;
    for(size_t i=0;i<count;++i) {
      const auto& c=configs[i];
      if(!c.id || c.kind<1 || c.kind>7 || !ids.insert(c.id).second || !gr1::PostFx::Valid(c.post)) return false;
      if(c.trigger_mask>7 || (c.trigger_mask && (c.kind!=1 || c.id!=2))) return false;
      for(float depth:c.envelope_depths) if(!std::isfinite(depth)) return false;
      for(const auto& row:c.depths) for(float depth:row) if(!std::isfinite(depth)) return false;
      GraphResourceRef resource;
      if(prior) for(const auto& n:prior->nodes) if(n.config.id==c.id && n.config.kind==c.kind) resource=n.resource;
      if(!resource) {resource=GraphResourceRef(new(std::nothrow) GraphResource);if(!resource || !resource->Init(c.id,c.kind)) return false;if(resource->numberz && !resource->numberz->Configure(c.post)) return false;}
      bool cv_mod=false, env_mod=false;
      const unsigned mod_targets=c.kind==1?7u:(c.kind==5?4u:0u);
      for(unsigned t=0;t<mod_targets;++t) {
        env_mod|=c.envelope_depths[t]!=0.f;
        for(unsigned source=0;source<8;++source) cv_mod|=c.depths[t][source]!=0.f;
      }
      nodes.push_back({c,resource,0,0,true,true,false,cv_mod,env_mod});
    }
    if(prior) for(const auto& n:prior->nodes) if(!ids.count(n.config.id) && n.wanted) {
      // Copy immutable descriptors only; dirty/effective belong to callback.
      nodes.push_back({n.config,n.resource,0,0,false,true,false,n.cv_modulated,n.env_modulated});
    }
    // Stable ID order fixes floating point accumulation and execution order.
    std::sort(nodes.begin(),nodes.end(),[](const Node& a,const Node& b){return a.config.id<b.config.id;});
    uses_shared_post=false;
    for(const auto& n:nodes) if(n.config.kind!=1 && !n.resource->numberz) uses_shared_post=true;
    size_t ins=2,outs=2;
    for(auto& n:nodes) {n.in=ins;ins+=2;n.out=outs;outs+=n.config.kind==1?4:2;}
    sources.resize(outs);destinations.resize(ins);reachable.resize(nodes.size());final_reachable.resize(nodes.size());source_prior.resize(outs,SIZE_MAX);
    if(prior) {
      source_prior[0]=0;source_prior[1]=1;
      for(const auto& n:nodes) for(unsigned p=0;p<(n.config.kind==1?4u:2u);++p)
        source_prior[n.out+p]=prior->Source(n.config.id,p);
      for(size_t i=0;i<prior->cells.size();++i) {
        const auto& c=prior->cells[i];
        if(c.target==0) continue;
        const auto s=Source(c.key.source,c.key.source_port),d=Destination(c.key.destination,c.key.destination_port);
        if(s!=SIZE_MAX && d!=SIZE_MAX) {Cell x;x.key=c.key;x.source=s;x.destination=d;x.target=0;x.prior=i;cells.push_back(x);}
      }
    }
    for(size_t i=0;i<route_count;++i) {
      const auto& r=routes[i];const auto s=Source(r.source,r.source_port),d=Destination(r.destination,r.destination_port);
      if(s==SIZE_MAX || d==SIZE_MAX || !std::isfinite(r.gain)) return false;
      bool found=false;
      for(auto& c:cells) if(Same(c.key,r)) {c.target=r.gain;c.key=r;found=true;break;}
      if(!found) {Cell c;c.key=r;c.source=s;c.destination=d;c.target=r.gain;cells.push_back(c);}
    }
    std::sort(cells.begin(),cells.end(),[](const Cell& a,const Cell& b){return a.destination<b.destination || (a.destination==b.destination && a.source<b.source);});
    const auto& envelope=cfg.motion.envelope;
    if(envelope.enabled && envelope.tap>=2) {
      const uint32_t id=envelope.tap==5?envelope.node:1;
      const uint32_t port=envelope.tap==3?2:envelope.tap==4?3:envelope.tap==5&&envelope.output?envelope.output+1:0;
      envelope_status=ids.count(id)?(on?1:3):2;
      if(envelope_status==1) {
        envelope_left=Source(id,port);envelope_right=Source(id,port?port:1);
        if(envelope_left==SIZE_MAX||envelope_right==SIZE_MAX) envelope_status=2;
        else for(size_t i=0;i<nodes.size();++i) if(nodes[i].config.id==id) reachable[i]=final_reachable[i]=1;
      }
    }
    Reachable(reachable,true);Reachable(final_reachable,false);
    if(on && prior && prior->enabled) {
      const auto contains=[](const GraphPlan& plan,const Node& node) {
        for(size_t i=0;i<plan.nodes.size();++i) if(plan.final_reachable[i] &&
          plan.nodes[i].config.id==node.config.id && plan.nodes[i].config.kind==node.config.kind) return true;
        return false;
      };
      bool added=false,removed=false;
      for(size_t i=0;i<nodes.size();++i) if(final_reachable[i] && !contains(*prior,nodes[i])) added=true;
      for(size_t i=0;i<prior->nodes.size();++i) if(prior->final_reachable[i] && !contains(*this,prior->nodes[i])) removed=true;
      replaces_processors=added && removed;
    }
    return true;
  }
  void Reachable(std::vector<uint8_t>& live,bool fading) {
    // Control-only projection keeps the fixed-point walk off the large node
    // descriptors. Stable IDs are resolved once; propagation order is retained.
    struct Link {size_t source,destination;};
    std::vector<Link> links;links.reserve(cells.size());
    const auto index=[&](uint32_t id) {
      const auto n=std::lower_bound(nodes.begin(),nodes.end(),id,
        [](const Node& n,uint32_t value){return n.config.id<value;});
      return n!=nodes.end() && n->config.id==id?size_t(n-nodes.begin()):SIZE_MAX;
    };
    for(const auto& c:cells) if(c.target!=0 || (fading && c.prior!=SIZE_MAX)) {
      const auto source=index(c.key.source);
      if(source!=SIZE_MAX) links.push_back({source,index(c.key.destination)});
    }
    bool changed=true;
    while(changed) {
      changed=false;
      for(const auto& link:links) if((link.destination==SIZE_MAX || live[link.destination]) && !live[link.source]) {
        live[link.source]=1;changed=true;
      }
    }
  }
  void Adopt(const GraphPlan* old,bool at_silence=false) {
    if(old) for(size_t i=0;i<sources.size();++i) if(source_prior[i]!=SIZE_MAX) sources[i]=old->sources[source_prior[i]];
    if(at_silence) settling=0;
    for(auto& c:cells) {
      if(at_silence) {c.current=c.target;c.step=0;c.remaining=0;continue;}
      if(old && c.prior!=SIZE_MAX) {
        const auto& p=old->cells[c.prior];c.current=p.current;
        if(c.target==p.target) {c.step=p.step;c.remaining=p.remaining;continue;}
      }
      c.remaining=882;c.step=float((double(c.target)-c.current)/882.);
    }
  }
  void Process(float left,float right,float* output,gr1_rings::Path& primary,gr1::PostFx& post,
               uint32_t gates,const uint32_t* excite,const float* cv,uint32_t rising,uint32_t source_frame,uint32_t post_frame,uint32_t source_mask,float envelope,bool envelope_on) {
    sources[0]=left;sources[1]=right;
    gr1_dsp::MixPrepared(cells,sources.data(),destinations.data(),destinations.size(),settling==0);
    if(uses_shared_post) post.Begin();
    const auto& live_mask=settling?reachable:final_reachable;
    for(size_t ni=0;ni<nodes.size();++ni) {auto& n=nodes[ni];
      if(!live_mask[ni]) {
        if(!n.cleared) {
          if(n.resource->path) n.resource->path->SetTriggerMask(0);
          std::fill(sources.begin()+n.out,sources.begin()+n.out+(n.config.kind==1?4:2),0.f);
          n.cleared=true;
        }
        continue;
      }
      n.cleared=false;
      float pair[2]={destinations[n.in],destinations[n.in+1]};
      if(n.config.kind==1) {
        auto& path=n.config.id==1?primary:*n.resource->path;
        if(n.config.id!=1) {
          const auto* s=n.config.sound;
          const bool mod_active=(source_mask && n.cv_modulated) || (envelope_on && n.env_modulated);
          if(n.dirty || (mod_active && source_frame%8==0)) {
            const float base[]={s[5],s[6],s[7],s[8],s[9],s[4],s[10]};
            for(unsigned t=0;t<7;++t) {
              float value=base[t];
              if(n.cv_modulated) for(unsigned source=0;source<8;++source) value+=cv[source]*n.config.depths[t][source];
              if(envelope_on && n.config.envelope_depths[t]!=0) value+=envelope*n.config.envelope_depths[t];
              n.effective[t]=gr1_motion::clamp(value,t==0?24.f:0.f,t==0?96.f:100.f);
            }
            const auto* e=n.effective;rings::Patch patch={e[1]*.01f,e[2]*.01f,e[3]*.01f,e[4]*.01f};
            const unsigned voices[]={1,2,4};
            path.Configure(unsigned(s[2]),voices[unsigned(s[3])],e[0],patch);
            path.SetMix(s[0]!=0?e[5]*.01f:0,s[1]!=0);path.SetWidth(e[6]*.01f);
          }
          path.SetTriggerMask(s[0]!=0 && (source_mask&2)?n.config.trigger_mask:0);
          if(rising) path.Trigger(rising);
        }
        gr1_rings::Stereo in={pair[0],pair[1]},out=in;
        const bool enabled=n.config.id==1?params.enabled!=0:n.config.sound[0]!=0;
        auto& fade=n.resource->enabled_fade;
        if(fade!=float(enabled)) fade+=std::max(-1.f/221.f,std::min(1.f/221.f,float(enabled)-fade));
        if(enabled || fade!=0) {
          // The original String uses stmlib's global PRNG. Scope it to this
          // node while its one consumer renders, preserving the legacy stream.
          const uint32_t previous=stmlib::Random::state();stmlib::Random::Seed(n.resource->random);
          path.Process(&in,&out,1);n.resource->random=stmlib::Random::state();stmlib::Random::Seed(previous);
        }
        if(fade==1.f) {pair[0]=out.l;pair[1]=out.r;}
        else if(fade!=0.f) {pair[0]=in.l+fade*(out.l-in.l);pair[1]=in.r+fade*(out.r-in.r);}
        auto raw=path.raw();raw.l*=fade;raw.r*=fade;sources[n.out+2]=raw.l;sources[n.out+3]=raw.r;
      } else {
        const unsigned stage=n.config.kind==2?0:n.config.kind==3?4:n.config.kind==4?1:n.config.kind==5?5:n.config.kind==6?2:3;
        if(n.resource->numberz) {
          const bool mod_active=(source_mask && n.cv_modulated) || (envelope_on && n.env_modulated);
          if(n.dirty || (mod_active && post_frame%64==0)) {
            auto resolved=n.config.post;
            for(unsigned t=0;t<4;++t) {
              float value=gr1::PostControl(n.config.post,29+t);
              if(n.cv_modulated) for(unsigned source=0;source<8;++source) value+=cv[source]*n.config.depths[t][source];
              if(envelope_on && n.config.envelope_depths[t]!=0) value+=envelope*n.config.envelope_depths[t];
              n.effective[t]=gr1_motion::clamp(value,0.f,100.f);
              if(n.effective[t]!=gr1::PostControl(n.config.post,29+t)) gr1::SetPostControl(resolved,29+t,n.effective[t]);
            }
            n.resource->numberz->Configure(resolved);
          }
          n.resource->numberz->Begin();n.resource->numberz->Process(pair);
        }
        else post.Stage(pair,stage,gates,excite);
      }
      n.dirty=false;
      sources[n.out]=pair[0];sources[n.out+1]=pair[1];
    }
    output[0]=destinations[0];output[1]=destinations[1];
    if(settling) --settling;
  }
};
struct AudioGraph {
  std::atomic<GraphPlan*> pending{nullptr}, retired{nullptr};
  float level=1.f,target=1.f,level_step=0.f;
  uint32_t level_remaining=0;
  std::atomic<bool> settled{true};
  GraphPlan* active=nullptr; // callback only
  GraphPlan* latest=nullptr; // control only; immutable descriptors
  ~AudioGraph() {delete pending.load();delete retired.load();delete active;}
  void Reclaim() {
    auto* plan=retired.exchange(nullptr,std::memory_order_acq_rel);
    if(plan) {delete plan;++graph_retirements;}
  }
  void Collect() {
    Reclaim();
    if(!latest || pending.load(std::memory_order_acquire) || !settled.load(std::memory_order_acquire)) return;
    bool prune=false;for(const auto& n:latest->nodes) if(!n.wanted) prune=true;
    for(const auto& c:latest->cells) if(c.target==0.f) prune=true;
    if(!prune) return;
    std::vector<GraphNodeConfig> n;std::vector<GraphRouteConfig> r;
    for(const auto& node:latest->nodes) if(node.wanted) n.push_back(node.config);
    for(const auto& cell:latest->cells) if(cell.target!=0.f) {auto route=cell.key;route.gain=cell.target;r.push_back(route);}
    Publish(latest->params,latest->enabled,n.data(),n.size(),r.data(),r.size());
  }
  int Prepare(const Params& cfg,bool on,const GraphNodeConfig* n,size_t count,const GraphRouteConfig* r,size_t routes) {
    Reclaim();
    return Publish(cfg,on,n,count,r,routes);
  }
  int Publish(const Params& cfg,bool on,const GraphNodeConfig* n,size_t count,const GraphRouteConfig* r,size_t routes) {
    if(pending.load(std::memory_order_acquire)) return 0;
    std::unique_ptr<GraphPlan> plan(new(std::nothrow) GraphPlan);
    if(!plan) return -1;
    if(!plan->Prepare(cfg,on,n,count,r,routes,latest)) return -1;
    latest=plan.get();settled.store(false,std::memory_order_release);pending.store(plan.release(),std::memory_order_release);return 1;
  }
  void Target(float value) {if(value==target)return;target=value;level_remaining=882;level_step=(target-level)/882.f;}
  float Advance() {if(level_remaining) level=--level_remaining?level+level_step:target;return level;}
  void Adopt() {
    if((active && active->settling) || retired.load(std::memory_order_acquire)) return;
    auto* wanted=pending.load(std::memory_order_acquire);
    if(!wanted) return;
    // Replacement graphs can each fit the device while their union cannot.
    // Reuse the existing output fade, then switch at zero without evaluating
    // old and new processors together. Gain-only and add/remove edits keep
    // their existing route ramps and retained processor histories.
    if((wanted->enabled!=(active && active->enabled) || wanted->replaces_processors) && level!=0.f) {Target(0.f);return;}
    auto* next=pending.exchange(nullptr,std::memory_order_acq_rel);
    if(!next) return;
    next->Adopt(active,next->replaces_processors);auto* old=active;active=next;Target(1.f);
    if(old) retired.store(old,std::memory_order_release);
  }
};
#endif
