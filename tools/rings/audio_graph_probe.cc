// Public production consumer acceptance. Never loads the proprietary engine.
#include <atomic>
#include <cstdio>
#include <pthread.h>
#include <sched.h>
#include <cassert>
#include <cstdlib>
#include <new>
#include <chrono>
#include <ctime>
#include <csignal>
#include <sys/resource.h>
static thread_local bool in_callback=false;
static std::atomic<unsigned> allocations{0},frees{0},locks{0};
static std::atomic<int> fail_after{-1};
void* operator new(size_t n) {if(fail_after.load()>=0 && fail_after.fetch_sub(1)==0) throw std::bad_alloc();if(in_callback) ++allocations;void* p=std::malloc(n);if(!p) std::abort();return p;}
void* operator new[](size_t n) {return ::operator new(n);}
void operator delete(void* p) noexcept {if(in_callback) ++frees;std::free(p);}
void operator delete[](void* p) noexcept {::operator delete(p);}
void* operator new(size_t n,const std::nothrow_t&) noexcept {try{return ::operator new(n);}catch(...){return nullptr;}}
void* operator new[](size_t n,const std::nothrow_t&) noexcept {try{return ::operator new[](n);}catch(...){return nullptr;}}
void operator delete(void* p,const std::nothrow_t&) noexcept {::operator delete(p);}
void operator delete[](void* p,const std::nothrow_t&) noexcept {::operator delete[](p);}
#ifdef GR1_GRAPH_WRAP_ALLOC
#include <pthread.h>
extern "C" {
void* __real_malloc(size_t);void* __real_calloc(size_t,size_t);void* __real_realloc(void*,size_t);void __real_free(void*);
int __real_pthread_mutex_lock(pthread_mutex_t*);int __real_pthread_cond_wait(pthread_cond_t*,pthread_mutex_t*);
void* __wrap_malloc(size_t n) {if(in_callback) ++allocations;return __real_malloc(n);}
void* __wrap_calloc(size_t n,size_t s) {if(in_callback) ++allocations;return __real_calloc(n,s);}
void* __wrap_realloc(void* p,size_t n) {if(in_callback) ++allocations;return __real_realloc(p,n);}
void __wrap_free(void* p) {if(in_callback) ++frees;__real_free(p);}
int __wrap_pthread_mutex_lock(pthread_mutex_t* p) {if(in_callback) ++locks;return __real_pthread_mutex_lock(p);}
int __wrap_pthread_cond_wait(pthread_cond_t* p,pthread_mutex_t* m) {if(in_callback) ++locks;return __real_pthread_cond_wait(p,m);}
}
#endif
#include "processor.cc"
static Params Settings() {
  Params p{};p.model=1;p.voices=1;p.mix=.35f;p.note=48;p.structure=.35f;p.brightness=.65f;p.damping=.7f;p.position=.3f;
  p.motion.settings=gr1_motion::Settings::Default();p.motion.settings.enabled=0;return p;
}
static void Process(Processor* p,const Params& cfg,const float* in,float* out,unsigned frames) {
  in_callback=true;int changed=gr1_rings_process(p,&cfg,frames,in,out);in_callback=false;
  if(!changed) std::copy(in,in+frames*2,out);
}
static void Warm(Processor* p,const Params& cfg) {
  float zero[256]={},out[256];
  for(int n=0;n<48;++n) {Process(p,cfg,zero,out,128);gr1_graph_collect(p);}
}
static GraphNodeConfig Node(uint32_t id,uint32_t kind) {GraphNodeConfig n{};n.id=id;n.kind=kind;n.sound[2]=1;n.sound[4]=100;n.sound[5]=48;n.sound[6]=35;n.sound[7]=65;n.sound[8]=70;n.sound[9]=30;n.sound[10]=100;return n;}
// Production transition that previously evaluated Dual Resonators plus both FX
// branches together during the route fade, exceeding the instrument's headroom.
static void ChainReplacementContracts() {
  const auto run=[](unsigned partition) {
    auto cfg=Settings();cfg.enabled=1;cfg.model=0;cfg.mix=.65f;cfg.post.enabled=8|32;
    cfg.post.numberz_program=0;cfg.post.numberz_mix=1;
    GraphNodeConfig nodes[]={Node(1,1),Node(2,1),Node(6,5),Node(8,7),Node(9,5),Node(10,5)};
    for(auto& n:nodes)n.post=cfg.post;
    nodes[1].sound[0]=1;nodes[1].sound[2]=2;nodes[1].sound[4]=65;nodes[1].sound[5]=55;
    nodes[4].post.numberz_program=nodes[5].post.numberz_program=1;
    GraphRouteConfig dual[]={{0,0,1,0,1},{0,1,1,1,1},{0,0,2,0,1},{0,1,2,1,1},{1,0,8,0,.5},{1,1,8,1,.5},{2,0,8,0,.5},{2,1,8,1,.5},{8,0,0,0,1},{8,1,0,1,1}};
    GraphRouteConfig saved[]={{0,0,6,0,1},{0,1,6,1,1},{0,0,10,0,1},{0,1,10,1,1},{6,0,8,0,.5},{6,1,8,1,.5},{10,0,8,0,.6},{10,1,8,1,.6},{8,0,0,0,1},{8,1,0,1,1}};
    auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);
    assert(gr1_graph_prepare(p,&cfg,1,nodes,6,dual,10)==1);Warm(p,cfg);
    std::vector<GraphResource*> resources;for(auto& n:p->graph.active->nodes)resources.push_back(n.resource.get());
    assert(gr1_graph_prepare(p,&cfg,1,nodes,6,saved,10)==1);
    assert(p->graph.pending.load()->replaces_processors);
    std::vector<float> pcm(4096*2),input(4096*2);
    for(unsigned i=0;i<4096;++i){input[i*2]=std::sin(float(i)*.071f)*4096;input[i*2+1]=std::cos(float(i)*.037f)*2048;}
    const auto alloc_before=allocations.load(),free_before=frees.load(),lock_before=locks.load();
    for(unsigned at=0;at<4096;) {
      const auto old_before=resources[0]->consumed.load()+resources[1]->consumed.load();
      const auto new_before=resources[2]->consumed.load()+resources[5]->consumed.load();
      const unsigned count=std::min(partition,4096-at);
      Process(p,cfg,input.data()+at*2,pcm.data()+at*2,count);
      if(partition==1) {
        const bool old_ran=resources[0]->consumed.load()+resources[1]->consumed.load()!=old_before;
        const bool new_ran=resources[2]->consumed.load()+resources[5]->consumed.load()!=new_before;
        assert(!(old_ran && new_ran));
      }
      at+=count;
    }
    assert(allocations==alloc_before && frees==free_before && locks==lock_before);
    assert(resources[4]->consumed==0); // Disconnected factory FX stays suspended.
    assert(resources[0]->consumed>0 && resources[5]->consumed>0);
    assert(p->graph.active->settling==0 && p->graph.level==1.f);
    for(unsigned i=0;i<resources.size();++i) assert(p->graph.active->nodes[i].resource.get()==resources[i]);
    for(float sample:pcm)assert(std::isfinite(sample));
    assert(pcm[881*2]==0 && pcm[881*2+1]==0);
    // Collection may publish the existing cleanup plan for zero old routes.
    Warm(p,cfg);
    saved[6].gain=saved[7].gain=.7f;
    assert(gr1_graph_prepare(p,&cfg,1,nodes,6,saved,10)==1);
    assert(!p->graph.pending.load()->replaces_processors);Warm(p,cfg);
    std::vector<GraphRouteConfig> added(saved,saved+10);
    added.insert(added.end(),{{0,0,9,0,1},{0,1,9,1,1},{9,0,8,0,.25},{9,1,8,1,.25}});
    assert(gr1_graph_prepare(p,&cfg,1,nodes,6,added.data(),added.size())==1);
    assert(!p->graph.pending.load()->replaces_processors);Warm(p,cfg);
    assert(gr1_graph_prepare(p,&cfg,1,nodes,6,saved,10)==1);
    assert(!p->graph.pending.load()->replaces_processors);Warm(p,cfg);
    gr1_rings_destroy(p);return pcm;
  };
  const auto reference=run(1);
  for(unsigned partition:{73u,128u,2048u})assert(run(partition)==reference);
  std::puts("PASS replacement topology fades through zero without concurrent old/new processors; exact PCM across1/73/128/2048 partitions, retained histories, disconnected suspension, gain/add/remove route ramps, no callback allocation/free/locks");
}
static void SecondaryTriggerIsolation() {
  struct Observation {std::vector<float> pcm,master;uint32_t secondary=0,primary=0;bool tail=false;};
  const auto run=[](unsigned mask,bool cycle,bool audio,bool primary) {
    auto cfg=Settings();cfg.enabled=primary;cfg.mix=1;
    cfg.motion.settings=gr1_motion::Settings::Default();cfg.motion.settings.enabled=2;
    cfg.motion.settings.marbles_hz=10;cfg.motion.trigger_mask=mask==2?0:mask;
    auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);
    GraphNodeConfig nodes[]={Node(1,1),Node(2,1)};nodes[1].sound[0]=1;
    GraphRouteConfig routes[]={{0,0,1,0,1},{0,1,1,1,1},{0,0,2,0,1},{0,1,2,1,1},{2,0,0,0,1},{primary?1u:2u,1,0,1,1}};
    assert(gr1_graph_prepare(p,&cfg,1,nodes,2,routes,6)==1);
    Observation observed;observed.pcm.reserve(89600*2);observed.master.reserve(89600*2);
    float input[256],output[256];
    for(unsigned block=0;block<700;++block) {
      bool edit=false;
      if(cycle && (block==220 || block==360)) {nodes[1].sound[0]=block==360;edit=true;}
      if(mask==2 && (block==200 || block==400)) {cfg.motion.trigger_mask=block==200?7:0;edit=true;}
      if(edit) assert(gr1_graph_prepare(p,&cfg,1,nodes,2,routes,6)==1);
      for(unsigned i=0;i<128;++i) {const unsigned n=block*128+i;const float burst=audio && n%4096<256?8192.f:0.f;
        input[i*2]=burst*std::sin(float(n)*.11f);input[i*2+1]=burst*std::cos(float(n)*.073f);}
      // Single-sample observation exposes both secondary output channels even
      // when the primary is independently routed to the master right channel.
      for(unsigned i=0;i<128;++i) {
        Process(p,cfg,input+i*2,output,1);
        float secondary[2]={};
        if(p->graph.active) {const auto at=p->graph.active->Source(2,0);secondary[0]=p->graph.active->sources[at];secondary[1]=p->graph.active->sources[at+1];}
        observed.pcm.push_back(secondary[0]);observed.pcm.push_back(secondary[1]);
        observed.master.push_back(output[0]);observed.master.push_back(output[1]);
        if(audio && block>370 && (block*128+i)%4096>512 && std::abs(secondary[0])>1e-7f) observed.tail=true;
      }
      gr1_graph_collect(p);
    }
    for(const auto& node:p->graph.active->nodes) if(node.config.id==2) observed.secondary=node.resource->path->external_strums();
    observed.primary=p->path.external_strums();gr1_rings_destroy(p);return observed;
  };
  for(bool cycle:{false,true}) {
    const auto plain=run(0,cycle,true,false);
    assert(plain.secondary==0 && plain.tail);
    for(unsigned mask:{7u,2u}) {const auto changed=run(mask,cycle,true,false);assert(changed.secondary==0 && changed.pcm==plain.pcm && changed.master==plain.master && changed.tail);}
    const auto silent=run(7,cycle,false,false);assert(silent.secondary==0);
    assert(std::all_of(silent.pcm.begin(),silent.pcm.end(),[](float v){return v==0.f;}));
    const auto primary=run(7,cycle,true,true);
    assert(primary.primary>0 && primary.secondary==0 && primary.pcm==plain.pcm);
    for(size_t i=4096;i<plain.master.size();i+=2) assert(primary.master[i]==plain.master[i]);
    std::printf("PASS secondary trigger isolation cycle=%u: masks0/7/live-toggle exact stereo PCM, external strums0, audio tail retained; primary strums%u\n",unsigned(cycle),primary.primary);
  }
}
static void InstanceModulation() {
  const auto run=[](unsigned partition,bool modulate,unsigned second_mask) {
    auto cfg=Settings();cfg.enabled=1;cfg.mix=1;
    cfg.motion.settings=gr1_motion::Settings::Default();cfg.motion.settings.enabled=3;
    cfg.motion.settings.marbles_hz=10;
    auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);
    GraphNodeConfig nodes[]={Node(1,1),Node(2,1),Node(9,5),Node(10,5)};
    nodes[1].sound[0]=1;nodes[1].trigger_mask=second_mask;
    for(unsigned n=2;n<4;++n) {nodes[n].post.enabled=32;nodes[n].post.numberz_program=7;nodes[n].post.numberz_mix=1;}
    if(modulate) {
      for(unsigned t=0;t<7;++t) for(unsigned source=0;source<8;++source) nodes[1].depths[t][source]=(source&1)?-2.f:3.f;
      for(unsigned t=0;t<4;++t) for(unsigned source=0;source<8;++source) nodes[2].depths[t][source]=(source&1)?-7.f:9.f;
    }
    GraphRouteConfig routes[]={{0,0,1,0,1},{0,1,1,1,1},{0,0,2,0,1},{0,1,2,1,1},{0,0,9,0,1},{0,1,9,1,1},{0,0,10,0,1},{0,1,10,1,1},{9,0,0,0,1},{10,1,0,1,1},{2,0,0,0,.1f}};
    assert(gr1_graph_prepare(p,&cfg,1,nodes,4,routes,11)==1);
    std::vector<float> audio(44100*4);float in[4096],out[4096];
    for(unsigned at=0;at<88200;) {
      const unsigned frames=std::min(partition,88200-at);
      for(unsigned i=0;i<frames;++i) {in[i*2]=std::sin(float(at+i)*.071f)*4096;in[i*2+1]=std::cos(float(at+i)*.043f)*2048;}
      Process(p,cfg,in,out,frames);std::copy(out,out+frames*2,audio.data()+at*2);at+=frames;
      gr1_graph_collect(p);
    }
    assert(p->path.external_strums()==0);
    const auto& graph=*p->graph.active;
    assert(graph.nodes[1].resource->path->external_strums() == (second_mask? graph.nodes[1].resource->path->external_strums():0));
    if(second_mask) assert(graph.nodes[1].resource->path->external_strums()>0);
    for(unsigned t=0;t<4;++t) assert(graph.nodes[3].effective[t]==gr1::PostControl(nodes[3].post,29+t));
    if(modulate) assert(graph.nodes[2].effective[0]!=graph.nodes[3].effective[0]);
    assert(!allocations && !frees && !locks);
    gr1_rings_destroy(p);return audio;
  };
  const auto mod=run(1,true,7),plain=run(1,false,0);
  bool changed=false;
  for(size_t i=0;i<mod.size();i+=2) {changed|=mod[i]!=plain[i];assert(mod[i+1]==plain[i+1]);}
  assert(changed);
  for(unsigned size:{73u,128u,2048u}) assert(mod==run(size,true,7));
  std::puts("PASS added-instance full56/32 source-control descriptors, same-program stereo isolation, secondary-only strums, exact1/73/128/2048 partitions and callback allocation/lock checks");
}
// Independent legacy closure, retained as the acceptance oracle for the
// compact control-only endpoint projection. No audio state is substituted.
static std::vector<uint8_t> ReferenceReachable(const GraphPlan& plan,bool fading) {
  std::vector<uint8_t> live(plan.nodes.size());bool changed=true;
  while(changed) {
    changed=false;
    for(const auto& c:plan.cells) if(c.target!=0 || (fading && c.prior!=SIZE_MAX)) {
      bool needed=c.key.destination==0;
      for(size_t i=0;i<plan.nodes.size();++i) if(plan.nodes[i].config.id==c.key.destination && live[i]) needed=true;
      if(needed) for(size_t i=0;i<plan.nodes.size();++i) if(plan.nodes[i].config.id==c.key.source && !live[i]) {live[i]=1;changed=true;}
    }
  }
  return live;
}
static void ReachabilityProjection() {
  auto cfg=Settings();auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);
  GraphNodeConfig nodes[]={Node(13,5),Node(9,5),Node(11,5),Node(10,5),Node(12,5)};
  GraphRouteConfig links[]={{0,0,9,0,1},{9,0,10,0,-.5f},{10,0,0,0,1},{9,0,9,0,.2f},
    {0,0,13,0,1},{13,0,12,0,1},{12,0,13,0,1},{11,0,0,0,1}};
  assert(gr1_graph_prepare(p,&cfg,1,nodes,5,links,8)==1);Warm(p,cfg);
  const auto check=[](const GraphPlan& plan) {
    assert(plan.reachable==ReferenceReachable(plan,true));
    assert(plan.final_reachable==ReferenceReachable(plan,false));
  };
  check(*p->graph.active);
  assert(p->graph.active->final_reachable==std::vector<uint8_t>({1,1,1,0,0}));
  // Remove the active output of11 while retaining its descriptor: the fading
  // closure must still run it, and the settled closure must suspend it.
  links[7].gain=0;
  assert(gr1_graph_prepare(p,&cfg,1,nodes,5,links,8)==1);
  const auto* pending=p->graph.pending.load();assert(pending);check(*pending);
  assert(pending->reachable==std::vector<uint8_t>({1,1,1,0,0}));
  assert(pending->final_reachable==std::vector<uint8_t>({1,1,0,0,0}));
  Warm(p,cfg);check(*p->graph.active);
  gr1_rings_destroy(p);
  std::puts("PASS compact reachability exactly matches legacy closure for signed/self routes, disconnected cycles and zero-gain fading endpoints with stable unsorted input IDs");
}
#include "envelope_probe.h"
static int Capacity(unsigned count,const char* topology,unsigned program=2,unsigned duration=8,const char* pcm=nullptr,
                    const char* state="active",unsigned callback=128,const std::vector<unsigned>& choices={},unsigned modulation_routes=2,unsigned voices=1,
                    const char* trace_path=nullptr,long stop_callback=-1,const char* envelope="off") {
  const bool full=std::strcmp(topology,"combined")==0;
  const bool parallel=std::strcmp(topology,"serial")!=0;
  const bool legacy=std::strcmp(topology,"legacy")==0;
  const bool disconnected=std::strcmp(state,"unreachable")==0;
  if(program>=53 || !duration || (voices!=1 && voices!=2 && voices!=4) || modulation_routes>kMotionPairCount || (!full && modulation_routes!=2) || (callback!=128 && callback!=256) ||
     (stop_callback>=0 && (!trace_path || uint64_t(stop_callback)>=(uint64_t(44100)*duration+callback-1)/callback)) ||
     (legacy && count) || (!legacy && std::strcmp(topology,"serial") && std::strcmp(topology,"parallel") && !full) ||
     (std::strcmp(state,"active") && std::strcmp(state,"off") && std::strcmp(state,"mix-zero") && !disconnected)) return 2;
  for(unsigned choice:choices) if(choice>=53) return 2;
  auto cfg=Settings();
  cfg.motion.envelope.attack=10;cfg.motion.envelope.release=150;cfg.motion.envelope.depths[1]=20;
  if(std::strcmp(envelope,"off")) {
    cfg.motion.envelope.enabled=1;
    if(!std::strcmp(envelope,"granular")) cfg.motion.envelope.tap=0;
    else if(!std::strcmp(envelope,"output")) cfg.motion.envelope.tap=1;
    else if(!std::strcmp(envelope,"resonate")) cfg.motion.envelope.tap=2;
    else if(!std::strcmp(envelope,"out")) cfg.motion.envelope.tap=3;
    else if(!std::strcmp(envelope,"aux")) cfg.motion.envelope.tap=4;
    else {char* end;const unsigned long node=std::strtoul(envelope,&end,10);if(end==envelope || *end || !node || node>UINT32_MAX)return 2;cfg.motion.envelope.tap=5;cfg.motion.envelope.node=node;}
  }
  const auto creation_start=std::chrono::steady_clock::now();
  auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);
  const double creation_ms=std::chrono::duration<double,std::milli>(std::chrono::steady_clock::now()-creation_start).count();
  std::vector<GraphNodeConfig> nodes;std::vector<GraphRouteConfig> routes;
  const auto connect=[&](unsigned source,unsigned destination,float gain=1.f){for(unsigned c=0;c<2;++c) routes.push_back({source,c,destination,c,gain});};
  if(full) {
    cfg.enabled=1;cfg.width=1;cfg.voices=voices;cfg.post.enabled=31;cfg.post.noise=.1f;
    cfg.motion.settings=gr1_motion::Settings::Default();cfg.motion.trigger_mask=7;cfg.motion.excite_masks[0]=1;cfg.motion.excite_masks[1]=4;
    cfg.motion.routes[0]={0,1,20.f};cfg.motion.routes[1]={5,3,-20.f};
    if(modulation_routes!=2) {
      for(auto& route:cfg.motion.routes) route={8,7,0};
      for(unsigned i=0;i<modulation_routes;++i) cfg.motion.routes[i]={i%8,modulation_routes>56?i/8:i%(7+gr1::kPostTargets),(i&1)?-3.f:3.f};
    }
    for(auto pair:{std::pair<unsigned,unsigned>{1,1},{2,1},{3,2},{4,3},{5,4},{7,6},{8,7}}) nodes.push_back(Node(pair.first,pair.second));
    nodes[1].sound[0]=1;nodes[1].sound[2]=2;nodes[1].sound[3]=voices==4?2:voices==2?1:0;
    connect(0,1);connect(0,2);connect(1,3,.5f);connect(2,3,.5f);connect(3,4);connect(4,5);
  }
  unsigned previous=full?5:0;
  for(unsigned n=0;n<count;++n) {auto node=Node(9+n,5);node.post.enabled=std::strcmp(state,"off")?32:0;node.post.numberz_mix=std::strcmp(state,"mix-zero")?1.f:0.f;node.post.numberz_program=choices.empty()?program:choices[n%choices.size()];node.envelope_depths[0]=10;nodes.push_back(node);connect(previous,node.id);if(!disconnected){if(parallel) connect(node.id,full?7:0,1.f/count);else previous=node.id;}}
  if(parallel && (!count || disconnected)) connect(previous,full?7:0);
  if(full) {if(!parallel)connect(previous,7);connect(7,8);connect(8,0);}else if(!parallel)connect(previous,0);
  const auto prep_start=std::chrono::steady_clock::now();
  assert(gr1_graph_prepare(p,&cfg,!legacy,nodes.data(),nodes.size(),routes.data(),routes.size())==1);
  const double preparation_ms=std::chrono::duration<double,std::milli>(std::chrono::steady_clock::now()-prep_start).count();
  const unsigned warm=44160,total=44100*duration;
  std::vector<float> input((warm+total)*2),times;times.reserve((total+callback-1)/callback);
  struct CallbackSpan {unsigned index,frames;double wall_us,cpu_us;};
  std::vector<CallbackSpan> spans;if(trace_path)spans.reserve((total+callback-1)/callback);
  for(unsigned n=0;n<warm+total;++n) {input[n*2]=std::sin(float(n)*.142f)*4096.f;input[n*2+1]=std::cos(float(n)*.062f)*2048.f;}
  std::vector<float> captured;if(pcm)captured.resize(total*2);
  float output[512];
  for(unsigned n=0;n<warm;n+=128){Process(p,cfg,input.data()+n*2,output,std::min(128u,warm-n));gr1_graph_collect(p);}
  if(!legacy) for(const auto& node:p->graph.active->nodes) if(node.config.kind==5) {
    const auto ni=&node-p->graph.active->nodes.data();
    // Disconnected capacity nodes are parallel input-fed branches. Only the
    // explicitly selected analysis node should wake without an audible edge.
    const bool analysis=cfg.motion.envelope.enabled && cfg.motion.envelope.tap==5 && cfg.motion.envelope.node==node.config.id;
    const bool expected=!disconnected || analysis;
    assert(bool(p->graph.active->final_reachable[ni])==expected);
    assert((node.resource->consumed.load(std::memory_order_relaxed)>0)==expected);
    assert(node.resource->numberz->active()==bool(std::strcmp(state,"off")));
  }
  std::fprintf(stderr,"[graph-capacity] program=%u instances=%u topology=%s warmup complete; steady begins\n",program,count,topology);
  double checksum=0;const std::clock_t start=std::clock();const auto wall_start=std::chrono::steady_clock::now();
  for(unsigned n=0;n<total;n+=callback) {
    const unsigned frames=std::min(callback,total-n);timespec cpu_before{},cpu_after{};
    if(trace_path)assert(!clock_gettime(CLOCK_THREAD_CPUTIME_ID,&cpu_before));
    const auto mark=std::chrono::steady_clock::now();
    if(stop_callback>=0 && n/callback==unsigned(stop_callback)) std::raise(SIGSTOP);
    Process(p,cfg,input.data()+(warm+n)*2,output,frames);
    const auto end=std::chrono::steady_clock::now();
    if(trace_path)assert(!clock_gettime(CLOCK_THREAD_CPUTIME_ID,&cpu_after));
    const double wall_us=std::chrono::duration<double,std::micro>(end-mark).count();
    times.push_back(wall_us);
    if(trace_path)spans.push_back({n/callback,frames,wall_us,(cpu_after.tv_sec-cpu_before.tv_sec)*1e6+(cpu_after.tv_nsec-cpu_before.tv_nsec)*.001});
    if(pcm)std::copy(output,output+frames*2,captured.data()+n*2);
    for(unsigned i=0;i<frames*2;++i) checksum+=output[i];
  }
  assert(std::isfinite(checksum));
  const double seconds=double(std::clock()-start)/CLOCKS_PER_SEC;
  const double wall_seconds=std::chrono::duration<double>(std::chrono::steady_clock::now()-wall_start).count();
  std::sort(times.begin(),times.end());struct rusage usage{};getrusage(RUSAGE_SELF,&usage);
  unsigned long rss=usage.ru_maxrss;
#ifndef __APPLE__
  rss*=1024;
#endif
  const auto percentile=[&](unsigned n){return times[(times.size()-1)*n/100];};
  std::printf("{\"envelope\":\"%s\",\"instances\":%u,\"program\":%u,\"topology\":\"%s\",\"state\":\"%s\",\"programs\":[",envelope,count,program,topology,state);
  for(unsigned n=0;n<count;++n) std::printf("%s%u",n?",":"",choices.empty()?program:choices[n%choices.size()]);
  std::printf("],\"combined\":%s,\"resonate_voices\":%u,\"modulation_routes\":%u,\"frames\":%u,\"rate\":44100,\"callback_frames\":%u,\"creation_ms\":%.6f,\"preparation_ms\":%.6f,\"cpu_seconds\":%.9f,\"wall_seconds\":%.9f,\"cpu_percent_one_core\":%.6f,\"callback_p50_us\":%.3f,\"callback_p95_us\":%.3f,\"callback_p99_us\":%.3f,\"callback_max_us\":%.3f,\"peak_rss_bytes\":%lu,\"checksum\":%.9g}\n",full?"true":"false",full?voices:0,full?modulation_routes:0,total,callback,creation_ms,preparation_ms,seconds,wall_seconds,seconds/(double(total)/44100.)*100.,percentile(50),percentile(95),percentile(99),times.back(),rss,checksum);
  if(trace_path) {
    FILE* file=std::fopen(trace_path,"wx");if(!file){std::perror(trace_path);gr1_rings_destroy(p);return 1;}
    std::fprintf(file,"callback,frames,wall_us,thread_cpu_us\n");
    for(const auto& span:spans)std::fprintf(file,"%u,%u,%.3f,%.3f\n",span.index,span.frames,span.wall_us,span.cpu_us);
    assert(!std::fclose(file));
  }
  if(pcm){auto* file=std::fopen(pcm,"wb");assert(file);assert(std::fwrite(captured.data(),sizeof(float),captured.size(),file)==captured.size());std::fclose(file);}
  gr1_rings_destroy(p);return 0;
}
int main(int argc,char** argv) {
  if(argc==2 && !std::strcmp(argv[1],"--chain-transition")) {ChainReplacementContracts();return 0;}
  if(argc>=4 && std::strcmp(argv[1],"--capacity")==0) {
    unsigned program=2,duration=8,callback=128,modulation_routes=2,voices=1;const char* pcm=nullptr;const char* state="active";std::vector<unsigned> choices;
    const char* trace_path=nullptr;long stop_callback=-1;const char* envelope="off";
    if(argc%2) return 2;
    for(int i=4;i+1<argc;i+=2) {
      const auto key=argv[i];const auto value=argv[i+1];
      if(!std::strcmp(key,"--program"))program=std::strtoul(value,nullptr,10);
      else if(!std::strcmp(key,"--seconds"))duration=std::strtoul(value,nullptr,10);
      else if(!std::strcmp(key,"--pcm"))pcm=value;
      else if(!std::strcmp(key,"--state"))state=value;
      else if(!std::strcmp(key,"--callback"))callback=std::strtoul(value,nullptr,10);
      else if(!std::strcmp(key,"--voices"))voices=std::strtoul(value,nullptr,10);
      else if(!std::strcmp(key,"--envelope"))envelope=value;
      else if(!std::strcmp(key,"--routes"))modulation_routes=std::strtoul(value,nullptr,10);
      else if(!std::strcmp(key,"--callback-trace"))trace_path=value;
      else if(!std::strcmp(key,"--stop-callback")){char* end;stop_callback=std::strtol(value,&end,10);if(end==value || *end || stop_callback<0)return 2;}
      else if(!std::strcmp(key,"--programs")){const char* at=value;do{char* end=nullptr;const auto choice=std::strtoul(at,&end,10);if(end==at || choice>=53 || (*end && *end!=',') || (*end==',' && !end[1]))return 2;choices.push_back(unsigned(choice));at=*end?end+1:end;}while(*at);}
      else return 2;
    }
    if(!choices.empty()) program=choices.front();
    return Capacity(unsigned(std::strtoul(argv[2],nullptr,10)),argv[3],program,duration,pcm,state,callback,choices,modulation_routes,voices,trace_path,stop_callback,envelope);
  }

  ChainReplacementContracts();
  EnvelopeContracts();
  SecondaryTriggerIsolation();
  InstanceModulation();
  ReachabilityProjection();
  static_assert(std::atomic<GraphPlan*>::is_always_lock_free,"Plan pointer must be lock free");
  auto cfg=Settings();
  auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);
  GraphRouteConfig dry[]={ {0,0,0,0,1}, {0,1,0,1,1} };
  assert(gr1_graph_prepare(p,&cfg,1,nullptr,0,dry,2)==1);Warm(p,cfg);
  float input[2]={.25f*32768,-.125f*32768},out[2];Process(p,cfg,input,out,1);assert(out[0]==input[0] && out[1]==input[1]);
  // Fail a vector allocation after the plan itself has been allocated.
  auto* before=p->graph.active;fail_after=1;
  assert(gr1_graph_prepare(p,&cfg,1,nullptr,0,dry,2)==-1);fail_after=-1;
  assert(p->graph.active==before && !p->graph.pending.load());
  Process(p,cfg,input,out,1);assert(out[0]==input[0] && out[1]==input[1]);
  std::puts("PASS preparation allocation failure returns C error and retains active PCM");
  while(p->graph_frame%64) Process(p,cfg,input,out,1);
  dry[0].gain=-.5f;assert(gr1_graph_prepare(p,&cfg,1,nullptr,0,dry,2)==1);
  float gain=1,step=(-.5f-gain)/882.f;
  for(unsigned n=1;n<=882;++n) {Process(p,cfg,input,out,1);gain=n==882?-.5f:gain+step;assert(out[0]==input[0]*gain);assert(out[1]==input[1]);}
  gr1_graph_collect(p);
  // Muted pass-through Breathe is an actual node. Its output edge delays one
  // sample; the left self connection makes an independently decoded recurrence.
  auto node=Node(3,2);GraphRouteConfig loop[]={{0,0,3,0,1},{3,0,0,0,1},{3,0,3,0,.5f}};
  assert(gr1_graph_prepare(p,&cfg,1,&node,1,loop,3)==1);Warm(p,cfg);
  float expected=0;
  for(unsigned n=0;n<3000;++n) {float x[2]={n==0?8192.f:0,0};Process(p,cfg,x,out,1);assert(out[0]==expected*32768.f);expected=x[0]/32768.f+.5f*expected;}
  gr1_graph_collect(p);gr1_rings_destroy(p);
  std::puts("PASS exact882-sample signed gain endpoints, stereo independence and one-sample feedback recurrence");
  const auto transition=[&](unsigned partition) {
    auto* context=static_cast<Processor*>(gr1_rings_create());assert(context);
    GraphRouteConfig pass[]={{0,0,0,0,1},{0,1,0,1,1}};
    assert(gr1_graph_prepare(context,&cfg,1,nullptr,0,pass,2)==1);
    std::vector<float> audio(8000*2),source(2048*2,3276.8f);
    for(unsigned pos=0;pos<8000;) {
      if(pos==4096) {gr1_graph_collect(context);assert(gr1_graph_prepare(context,&cfg,0,nullptr,0,pass,2)==1);}
      const unsigned end=pos<4096?4096:8000;
      const unsigned count=std::min(partition,end-pos);Process(context,cfg,source.data(),audio.data()+pos*2,count);pos+=count;gr1_graph_collect(context);
    }
    assert(audio[881*2]==0 && audio[896*2]>0 && audio[2047*2]==source[0]);
    assert(audio[(4096+881)*2]==0 && audio[(4096+896)*2]>0 && audio.back()==source[0]);
    gr1_rings_destroy(context);return audio;
  };
  const auto on_off=transition(1);
  for(unsigned partition:{73u,128u,2048u}) assert(on_off==transition(partition));
  std::puts("PASS complete Matrix On/Off fades are exact across1/73/128/2048 host partitions, with fixed64-sample adoption");
  // Real Rings Out/Aux precede Width; the second resonator owns its history.
  cfg.enabled=1;cfg.mix=1;cfg.width=0;
  p=static_cast<Processor*>(gr1_rings_create());assert(p);
  GraphNodeConfig resonators[]={Node(1,1),Node(2,1)};
  resonators[1].sound[0]=1;resonators[1].sound[2]=2;
  GraphRouteConfig resonance[]={{0,0,1,0,1},{0,1,1,1,1},{0,0,2,0,1},{0,1,2,1,1},{1,2,0,0,1},{2,3,0,1,1}};
  assert(gr1_graph_prepare(p,&cfg,1,resonators,2,resonance,6)==1);Warm(p,cfg);
  bool raw_split=false,independent=false;
  for(unsigned i=0;i<16000;++i) {
    float x[2]={std::sin(float(i)*.043f)*4096.f,std::cos(float(i)*.071f)*2048.f};Process(p,cfg,x,out,1);
    auto* g=p->graph.active;
    const auto a=g->Source(1,0),b=g->Source(2,0);
    assert(g->sources[a]==g->sources[a+1]); // Width0 folded stereo
    raw_split|=g->sources[a+2]!=g->sources[a+3];
    independent|=g->sources[a+2]!=g->sources[b+2];
  }
  assert(raw_split && independent);gr1_rings_destroy(p);cfg=Settings();
  std::puts("PASS two real Rings histories, actual Out/Aux and retained Width0 stereo");
  // Decode each graph output independently with two standalone instances of
  // the SAME NumberZ stage owner, including the explicit one-sample output edge.
  p=static_cast<Processor*>(gr1_rings_create());assert(p);
  gr1::NumberZStage oracle[2];assert(oracle[0].Init() && oracle[1].Init());
  GraphNodeConfig programs[]={Node(9,5),Node(10,5)};
  GraphRouteConfig pairs[]={{0,0,9,0,1},{0,1,9,1,1},{0,0,10,0,1},{0,1,10,1,1},{9,0,0,0,1},{10,1,0,1,1},{2,0,0,0,.1f}};
  float previous[2][2]={{0,0},{0,0}};
  for(unsigned program=0;program<gr1_numberz::kProgramCount;++program) {
    for(unsigned n=0;n<2;++n) {programs[n].post.enabled=32;programs[n].post.numberz_program=n?gr1_numberz::kProgramCount-1-program:program;programs[n].post.numberz_pots[n]=.23f;assert(oracle[n].Configure(programs[n].post));}
    assert(gr1_graph_prepare(p,&cfg,1,programs,2,pairs,6)==1);Warm(p,cfg);
    const unsigned warm=program?6144:6144-896;
    for(unsigned i=0;i<warm;++i) for(unsigned n=0;n<2;++n) {float pair[2]={};oracle[n].Begin();oracle[n].Process(pair);previous[n][0]=pair[0];previous[n][1]=pair[1];}
    for(unsigned i=0;i<1024;++i) {
      float x[2]={std::sin(float(i)*.037f)*4096.f,std::cos(float(i)*.089f)*2048.f};Process(p,cfg,x,out,1);
      assert(out[0]==previous[0][0]*32768.f && out[1]==previous[1][1]*32768.f);
      for(unsigned n=0;n<2;++n){float pair[2]={x[0]/32768.f,x[1]/32768.f};oracle[n].Begin();oracle[n].Process(pair);previous[n][0]=pair[0];previous[n][1]=pair[1];}
    }
    gr1_graph_collect(p);
  }
  gr1_rings_destroy(p);
  std::puts("PASS all53 programs on both independent graph instances against standalone stage PCM, including live program transitions");
  {
    p=static_cast<Processor*>(gr1_rings_create());assert(p);
    GraphNodeConfig serial[]={Node(9,5),Node(10,5)};serial[0].post.enabled=serial[1].post.enabled=32;serial[1].post.numberz_program=1;
    gr1::NumberZStage reference[2];for(unsigned n=0;n<2;++n){assert(reference[n].Init());assert(reference[n].Configure(serial[n].post));}
    GraphRouteConfig links[]={{0,0,9,0,1},{0,1,9,1,1},{9,0,10,0,1},{9,1,10,1,1},{10,0,0,0,1},{10,1,0,1,1}};
    assert(gr1_graph_prepare(p,&cfg,1,serial,2,links,6)==1);Warm(p,cfg);
    float prior[2][2]={{0,0},{0,0}};
    for(unsigned i=0;i<5248;++i){float a[2]={},b[2]={prior[0][0],prior[0][1]};reference[0].Begin();reference[0].Process(a);reference[1].Begin();reference[1].Process(b);std::copy(a,a+2,prior[0]);std::copy(b,b+2,prior[1]);}
    bool tail=false;
    for(unsigned i=0;i<22050;++i){float x[2]={i<4096?std::sin(float(i)*.07f)*4096.f:0.f,i<4096?std::cos(float(i)*.09f)*2048.f:0.f};Process(p,cfg,x,out,1);
      assert(out[0]==prior[1][0]*32768.f && out[1]==prior[1][1]*32768.f);if(i>4096 && (out[0]!=0 || out[1]!=0))tail=true;
      float a[2]={x[0]/32768.f,x[1]/32768.f},b[2]={prior[0][0],prior[0][1]};reference[0].Begin();reference[0].Process(a);reference[1].Begin();reference[1].Process(b);std::copy(a,a+2,prior[0]);std::copy(b,b+2,prior[1]);}
    assert(tail);gr1_rings_destroy(p);
    std::puts("PASS serial NumberZ routing and continuing tails against independent scheduled stage PCM");
  }
  // Multiple simultaneous full-rate NumberZ processors with independent state.
  p=static_cast<Processor*>(gr1_rings_create());assert(p);
  GraphNodeConfig nodes[]={Node(9,5),Node(10,5),Node(11,5)};
  for(auto& n:nodes) n.post.enabled=32;
  nodes[1].post.numberz_program=7;nodes[2].post.numberz_program=43;
  GraphRouteConfig parallel[]={{0,0,9,0,1},{0,1,9,1,1},{0,0,10,0,1},{0,1,10,1,1},{9,0,0,0,.4f},{10,1,0,1,.7f}};
  assert(gr1_graph_prepare(p,&cfg,1,nodes,3,parallel,6)==1);Warm(p,cfg);
  assert(p->graph.active->final_reachable[0] && p->graph.active->final_reachable[1] && !p->graph.active->final_reachable[2]);
  auto* retained=p->graph.active->nodes[0].resource.get();
  float signal[256],audio[256];for(unsigned i=0;i<256;++i) signal[i]=std::sin(float(i)*.07f)*2048;
  bool changed=false;for(unsigned n=0;n<128;++n){Process(p,cfg,signal,audio,128);for(unsigned i=0;i<256;++i){assert(std::isfinite(audio[i]));changed|=audio[i]!=signal[i];}}assert(changed);
  // Remove an unrelated instance and publish more edits during its fade. A
  // pending plan remains complete; later edits coalesce on the control side.
  assert(gr1_graph_prepare(p,&cfg,1,nodes,2,parallel,6)==1);Process(p,cfg,signal,audio,128);
  parallel[4].gain=.3f;assert(gr1_graph_prepare(p,&cfg,1,nodes,2,parallel,6)==1);
  parallel[4].gain=.2f;assert(gr1_graph_prepare(p,&cfg,1,nodes,2,parallel,6)==0);
  Warm(p,cfg);assert(gr1_graph_prepare(p,&cfg,1,nodes,2,parallel,6)==1);Warm(p,cfg);
  assert(p->graph.active->nodes[0].resource.get()==retained);
  assert(p->graph.active->nodes.size()==2);
  std::puts("PASS simultaneous independent NumberZ audio with legacy Off, unreachable suspension, rapid coalescing and retained histories");
  // Producer and callback overlap through the actual pending/retired handshake.
  std::atomic<bool> stop{false};std::atomic<unsigned> accepted{0};
  struct ControlContext {Processor* processor;Params* params;GraphNodeConfig* nodes;GraphRouteConfig* routes;std::atomic<bool>* stop;std::atomic<unsigned>* accepted;};
  ControlContext context={p,&cfg,nodes,parallel,&stop,&accepted};
  const auto publish=+[](void* raw)->void* {
    auto& c=*static_cast<ControlContext*>(raw);
    for(unsigned n=0;n<10000000 && c.accepted->load()<128;++n) {
      c.routes[4].gain=(n&1)?.25f:.5f;
      if(gr1_graph_prepare(c.processor,c.params,1,c.nodes,(c.accepted->load()&1)?3:2,c.routes,6)==1) ++*c.accepted;
      sched_yield();
    }
    c.stop->store(true);return nullptr;
  };
  pthread_t control;assert(pthread_create(&control,nullptr,publish,&context)==0);
  while(!stop.load()) Process(p,cfg,signal,audio,128);
  assert(pthread_join(control,nullptr)==0);Warm(p,cfg);assert(accepted==128);
  assert(gr1_graph_prepare(p,&cfg,0,nodes,2,parallel,6)==1);Warm(p,cfg);
  Process(p,cfg,input,out,1);assert(out[0]==input[0] && out[1]==input[1]);
  std::puts("PASS matrix Off returns exact legacy bypass after the mode fade, retaining saved node resources");
  assert(!allocations && !frees && !locks);
  gr1_rings_destroy(p);
#ifdef GR1_GRAPH_WRAP_ALLOC
  std::puts("Instrumentation: C++ new/delete, malloc/calloc/realloc/free and pthread lock/wait");
#else
  std::puts("Instrumentation: C++ new/delete only; C allocator and pthread wrappers require Linux");
#endif
  std::printf("PASS concurrent publication %u plans; callback new/delete=%u/%u, wrapped allocator/lock events=%u/%u/%u; stage storage=%zu bytes\n",unsigned(accepted),unsigned(allocations),unsigned(frees),unsigned(allocations),unsigned(frees),unsigned(locks),sizeof(gr1::NumberZStage));
}
