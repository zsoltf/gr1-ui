// Private C ABI around the pinned, separately compiled original Rings DSP.
// No engine, audio backend, I/O or worker thread. One audio consumer per
// handle.
#include "path.h"
#undef LUT_SINE
#undef LUT_SINE_SIZE
#include "motion.h"
#include "post_mod.h"
#include <cstdlib>
#include <new>
#include "envelope.h"

struct MotionRoute {uint32_t source,target;float amount;};
static constexpr unsigned kMotionPairCount = 8 * (7 + gr1::kPostTargets);
static constexpr unsigned kMotionRouteCapacity = kMotionPairCount + 56;
struct MotionConfig {EnvelopeConfig envelope;gr1_motion::Settings settings;MotionRoute routes[kMotionRouteCapacity];uint32_t trigger_mask;uint32_t excite_masks[2];};
static_assert(sizeof(MotionConfig)==4768,"Motion ABI size");
struct Params {
  uint32_t enabled, bypass, model, voices;
  float mix, note, structure, brightness, damping, position, width;
  MotionConfig motion;
  gr1::PostSettings post;
};
static_assert(sizeof(Params) == 4968, "C ABI parameter size");
#include "audio_graph.h"
struct Processor {
  AudioGraph graph;
  EnvelopeFollower envelope;
  uint32_t graph_frame;
  gr1_rings::Path path;
  float fade;
  bool running;
  gr1_motion::Sources motion;
  uint32_t motion_frame, previous_gates;
  float cv[8], effective[7], post_effective[gr1::kPostTargets];
  uint32_t post_frame;
  bool motion_running;
  bool has_cached_cfg;
  Params cached_cfg;
  uint16_t rings_routes[kMotionRouteCapacity], post_routes[kMotionRouteCapacity];
  unsigned rings_count, post_count;
  bool rings_routed_cv, post_routed_cv, env_rings_routed, env_post_routed;
  float post_base[gr1::kPostTargets];
  gr1::PostFx post;
};
#define API extern "C" __attribute__((visibility("default")))
API uint32_t gr1_rings_abi() { return 18; }
API uint32_t gr1_rings_params_size() { return sizeof(Params); }
API void *gr1_rings_create() {
  void *memory = std::calloc(1, sizeof(Processor));
  if (!memory)
    return nullptr;
  auto *p = new (memory) Processor;
  p->path.Init(44100, 0, 1, false);
  p->motion.Init(44100);
  if (!p->post.Init()) { p->~Processor(); std::free(p); return nullptr; }
  return p;
}
API void gr1_rings_destroy(void *context) {
  auto *p = static_cast<Processor *>(context);
  if (p) {
    p->~Processor();
    std::free(p);
  }
}
// Finalization is inside the existing sample loop only while Envelope runs.
// Output observes the same native-scale multiplication as the outer mode fade.
static void EnvelopeSample(Processor* p,const Params* cfg,float* output,const float* gains,uint32_t i,
                           float left,float right,gr1_rings::Stereo mix,gr1_rings::Stereo raw,uint32_t fixed_node_status) {
  if(!cfg->motion.envelope.enabled) return;
  if(gains) {output[0]*=gains[i];output[1]*=gains[i];}
  const auto& e=cfg->motion.envelope;
  uint32_t status=1;
  if(e.tap==1) {left=output[0]/32768.f;right=output[1]/32768.f;}
  else if(p->graph.active && p->graph.active->enabled && e.tap>=2) {
    const auto& g=*p->graph.active;status=g.envelope_status;
    if(status==1) {left=g.sources[g.envelope_left];right=g.sources[g.envelope_right];}
  } else if(e.tap==2) {left=mix.l;right=mix.r;}
  else if(e.tap==3 || e.tap==4) left=right=e.tap==3?raw.l:raw.r;
  else if(e.tap==5) status=fixed_node_status;
  p->envelope.Next(left,right,status);
}
static int ProcessCore(void *context, const Params *cfg, uint32_t frames,
                          const float *input, float *output,const float* final_gains=nullptr) {
  auto *p = static_cast<Processor *>(context);
  if (!p || !cfg || !input || !output || frames > 2048)
    return 0;
  const bool same_cfg = p->has_cached_cfg && std::memcmp(&p->cached_cfg, cfg, sizeof(Params)) == 0;
  if (!same_cfg) {
    if (cfg->model > 2 || (cfg->voices != 1 && cfg->voices != 2 && cfg->voices != 4))
      return 0;
    const float values[] = {cfg->mix,        cfg->note,    cfg->structure,
                            cfg->brightness, cfg->damping, cfg->position, cfg->width};
    for (float value : values)
      if (!std::isfinite(value))
        return 0;
    if(cfg->motion.settings.enabled>3 || cfg->motion.trigger_mask>7 || cfg->motion.excite_masks[0]>7 || cfg->motion.excite_masks[1]>7) return 0;
    const float source_values[]={cfg->motion.settings.tides_hz,cfg->motion.settings.slope,
      cfg->motion.settings.shape,cfg->motion.settings.smoothness,cfg->motion.settings.shift,
      cfg->motion.settings.marbles_hz,cfg->motion.settings.bias,cfg->motion.settings.spread,
      cfg->motion.settings.steps,cfg->motion.settings.deja_vu,cfg->motion.settings.jitter};
    for(float value:source_values) if(!std::isfinite(value)) return 0;
    for(const auto& route:cfg->motion.routes) if(!std::isfinite(route.amount)) return 0;
    if (!gr1::PostFx::Valid(cfg->post) || !EnvelopeFollower::Valid(cfg->motion.envelope)) return 0;
    // Classify only when controls change, preserving saved arithmetic order.
    p->rings_count = 0;
    p->post_count = 0;
    p->rings_routed_cv = false;
    p->post_routed_cv = false;
    for (unsigned index=0;index<kMotionRouteCapacity;++index) {
      const auto& route=cfg->motion.routes[index];
      if (route.source < 8 && route.target < 7) {
        p->rings_routes[p->rings_count++]=index;
        p->rings_routed_cv |= route.amount != 0.f;
      }
      if (route.source < 8 && route.target >= 7 && route.target < 7 + gr1::kPostTargets && route.amount != 0.f) {
        p->post_routes[p->post_count++]=index;
        p->post_routed_cv = true;
      }
    }
    p->env_rings_routed = false;
    p->env_post_routed = false;
    for (unsigned t = 0; t < 7; ++t) p->env_rings_routed |= cfg->motion.envelope.depths[t] != 0.f;
    for (unsigned t = 7; t < 40; ++t) p->env_post_routed |= cfg->motion.envelope.depths[t] != 0.f;
    for (unsigned t = 0; t < gr1::kPostTargets; ++t) p->post_base[t] = gr1::PostControl(cfg->post, t);
    p->cached_cfg = *cfg;
    p->has_cached_cfg = true;
  }
  // An empty callback cannot advance sources or start/reset a transport.
  if (frames == 0) return 1;
  const bool envelope=cfg->motion.envelope.enabled!=0;
  p->envelope.Configure(cfg->motion.envelope);
  uint32_t fixed_node_status=3;
  if(envelope && cfg->motion.envelope.tap==5) {
    const auto id=cfg->motion.envelope.node;
    fixed_node_status=(!p->graph.active && id>0 && id<9)?3:2;
    if(p->graph.active) for(const auto& n:p->graph.active->nodes) if(n.wanted && n.config.id==id) {fixed_node_status=3;break;}
  }
  if(p->graph.active && !p->graph.active->enabled) p->graph.active->settling=0;
  const bool rings_routed = p->rings_routed_cv;
  const bool env_rings = envelope && p->env_rings_routed;
  const bool env_post = envelope && p->env_post_routed;
  const bool legacy_post_live = p->post_routed_cv || cfg->motion.excite_masks[0] || cfg->motion.excite_masks[1];
  const bool post_routed = p->post_routed_cv || env_post;
  // Keep PostFx block-processed whenever it needs no per-sample CV/gate/envelope
  // modulation and Envelope does not feed final Output (tap==1) back into Rings.
  const bool env_needs_inline_post = envelope && (final_gains != nullptr ||
      (cfg->motion.envelope.tap == 1 && env_rings));
  const bool post_live = post_routed || cfg->motion.excite_masks[0] || cfg->motion.excite_masks[1] || env_needs_inline_post;
  const bool env_post_block_tap = envelope && !post_live && cfg->motion.envelope.tap == 1;
  const float* post_base = p->post_base;
  if (!post_routed) {
    p->post.Configure(cfg->post);
    std::copy(post_base, post_base + gr1::kPostTargets, p->post_effective);
  }
  const float base[]={cfg->note,cfg->structure*100.f,cfg->brightness*100.f,
    cfg->damping*100.f,cfg->position*100.f,cfg->mix*100.f,cfg->width*100.f};
  const bool graph_live=p->graph.active && p->graph.active->enabled;
  const bool legacy_source_path=graph_live || cfg->enabled || p->fade!=0 || legacy_post_live;
  const bool motion = legacy_source_path && cfg->motion.settings.enabled != 0;
  const bool rings_running = cfg->enabled || p->fade != 0;
  const bool rings_modulated = (motion && rings_routed) || env_rings;
  if (!rings_running || !rings_modulated)
    std::copy(base,base+7,p->effective);
  if (!graph_live && !cfg->enabled && p->fade == 0 && !post_live && !envelope) {
    p->running = false;
    p->motion_running = false;
    p->post_frame += frames;
    p->previous_gates = 0;
    p->path.SetTriggerMask(0);
    std::fill(p->cv,p->cv+8,0.f);
    if (!p->post.active()) return 0;
    std::copy(input, input + frames * 2, output);
    for (uint32_t i=0; i<frames*2; ++i) output[i] /= 32768.f;
    p->post.Process(output, frames);
    for (uint32_t i=0; i<frames*2; ++i) output[i] *= 32768.f;
    return 1;
  }
  const bool rings_starting = rings_running && !p->running;
  if (rings_starting) {
    if(!graph_live) p->path.Reset();
    p->running = true;
    // Sources can already be running for Filters. Rings transport must not
    // reset their control clock or turn a held gate into a fresh rising edge.
  }
  if (!rings_modulated || !rings_running) {
    rings::Patch patch = {std::max(0.f, std::min(1.f, cfg->structure)),
                          std::max(0.f, std::min(1.f, cfg->brightness)),
                          std::max(0.f, std::min(1.f, cfg->damping)),
                          std::max(0.f, std::min(1.f, cfg->position))};
    p->path.Configure(cfg->model, cfg->voices,
                      std::max(0.f, std::min(127.f, cfg->note)), patch);
    p->path.SetMix(cfg->mix, cfg->bypass != 0);
    p->path.SetWidth(cfg->width);
  }
  p->path.SetTriggerMask(cfg->enabled && (cfg->motion.settings.enabled & 2) ? cfg->motion.trigger_mask : 0);
  if(legacy_source_path && !p->motion_running) {
    p->motion.Init(44100); p->motion_frame = 0; p->previous_gates = 0;
  }
  p->motion_running = legacy_source_path;
  if(motion) p->motion.Configure(cfg->motion.settings);
  else std::fill(p->cv,p->cv+8,0.f);
  const bool note_clamped = cfg->note < 24.f || cfg->note > 96.f;
  const unsigned rings_count = p->rings_count;
  const unsigned post_count = p->post_count;
  const uint16_t* rings_routes = p->rings_routes;
  const uint16_t* post_routes = p->post_routes;
  const float step = 1.f / (44100 * .005f);
  for (uint32_t i = 0; i < frames; ++i) {
    uint32_t rising=0;
    if(motion) {
      p->motion.Next(p->cv);
      const uint32_t gates = p->motion.gates();
      rising=gates & ~p->previous_gates;
      if (rising) p->path.Trigger(rising);
      p->previous_gates = gates;
    }
    const uint32_t control_frame=motion?p->motion_frame:p->post_frame;
    // Retain source time; follower-only consumers use the existing post clock.
    if(rings_modulated || ((motion || envelope) && note_clamped)) {
      if(rings_running && (control_frame%8==0 || (rings_starting && i==0))) {
        std::copy(base,base+7,p->effective);
        for(unsigned r=0;r<rings_count;++r) {
          const auto& route=cfg->motion.routes[rings_routes[r]];
          p->effective[route.target]+=p->cv[route.source]*route.amount;
        }
        if(env_rings) for(unsigned t=0;t<7;++t) if(cfg->motion.envelope.depths[t]!=0) p->effective[t]+=p->envelope.value*cfg->motion.envelope.depths[t];
        for(int target=0;target<7;++target)
          p->effective[target]=gr1_motion::clamp(p->effective[target],target==0?24.f:0.f,target==0?96.f:100.f);
        rings::Patch mod_patch={p->effective[1]*.01f,p->effective[2]*.01f,p->effective[3]*.01f,p->effective[4]*.01f};
        p->path.Configure(cfg->model,cfg->voices,p->effective[0],mod_patch);
        p->path.SetMix(p->effective[5]*.01f,cfg->bypass!=0);
        p->path.SetWidth(p->effective[6]*.01f);
      }
    }
    if(motion) ++p->motion_frame;
    if (!motion) p->previous_gates = 0;
    if (post_routed && p->post_frame % 64 == 0) {
      gr1::PostSettings resolved = cfg->post;
      std::copy(post_base, post_base + gr1::kPostTargets, p->post_effective);
      float offsets[gr1::kPostTargets] = {};
      uint64_t touched = 0;
      for (unsigned r=0;r<post_count;++r) {
        const auto& route=cfg->motion.routes[post_routes[r]];
        const unsigned t = route.target - 7;
        offsets[t] += p->cv[route.source] * route.amount;
        touched |= uint64_t(1) << t;
      }
      if(env_post) for(unsigned t=0;t<gr1::kPostTargets;++t) if(cfg->motion.envelope.depths[t+7]!=0) {
        offsets[t]+=p->envelope.value*cfg->motion.envelope.depths[t+7];touched|=uint64_t(1)<<t;
      }
      for (unsigned t = 0; t < gr1::kPostTargets; ++t) if ((touched & (uint64_t(1) << t)) && offsets[t] != 0.f) {
        p->post_effective[t] = gr1_motion::clamp(post_base[t] + offsets[t], t == 11 ? 10.f : 0.f, gr1::PostMaximum(t));
        gr1::SetPostControl(resolved, t, p->post_effective[t]);
      }
      p->post.Configure(resolved);
    }
    ++p->post_frame;
    if(p->graph.active && p->graph.active->enabled) {
      float pair[2];
      p->graph.active->Process(input[i*2]/32768.f,input[i*2+1]/32768.f,pair,p->path,p->post,
        p->previous_gates,cfg->motion.excite_masks,p->cv,rising,control_frame,p->post_frame-1,cfg->motion.settings.enabled,p->envelope.value,envelope);
      output[i*2]=pair[0]*32768.f;output[i*2+1]=pair[1]*32768.f;
      EnvelopeSample(p,cfg,output+i*2,final_gains,i,input[i*2]/32768.f,input[i*2+1]/32768.f,{},{},fixed_node_status);
      continue;
    }
    gr1_rings::Stereo in = {input[i * 2] / 32768.f, input[i * 2 + 1] / 32768.f},
                      out;
    if (rings_running) p->path.Process(&in, &out, 1);
    else out = in;
    float target = cfg->enabled ? 1.f : 0.f;
    p->fade += std::max(-step, std::min(step, target - p->fade));
    float left = out.l * 32768.f, right = out.r * 32768.f;
    if (p->fade == 0) {
      output[i * 2] = input[i * 2];
      output[i * 2 + 1] = input[i * 2 + 1];
    } else if (p->fade == 1) {
      output[i * 2] = left;
      output[i * 2 + 1] = right;
    } else {
      output[i * 2] = input[i * 2] + p->fade * (left - input[i * 2]);
      output[i * 2 + 1] =
          input[i * 2 + 1] + p->fade * (right - input[i * 2 + 1]);
    }
    const gr1_rings::Stereo envelope_mix=envelope?gr1_rings::Stereo{output[i*2]/32768.f,output[i*2+1]/32768.f}:gr1_rings::Stereo{};
    if (post_live && p->post.active()) {
      float pair[2] = {output[i * 2] / 32768.f, output[i * 2 + 1] / 32768.f};
      p->post.Process(pair, 1, p->previous_gates, cfg->motion.excite_masks);
      output[i * 2] = pair[0] * 32768.f; output[i * 2 + 1] = pair[1] * 32768.f;
    }
    if(envelope && !env_post_block_tap) {
      auto raw=p->path.raw();raw.l*=p->fade;raw.r*=p->fade;
      EnvelopeSample(p,cfg,output+i*2,final_gains,i,in.l,in.r,envelope_mix,raw,fixed_node_status);
    }
  }
  if(graph_live) for(size_t n=0;n<p->graph.active->nodes.size();++n) {
    const auto& graph=*p->graph.active;
    if((graph.settling?graph.reachable:graph.final_reachable)[n]) graph.nodes[n].resource->consumed.fetch_add(frames,std::memory_order_relaxed);
  }
  if (!cfg->enabled && p->fade == 0) {
    p->running = false;
  }
  if (!graph_live && !post_live) {
    if (p->post.active()) {
      for (uint32_t i=0; i<frames*2; ++i) output[i] /= 32768.f;
      p->post.Process(output, frames);
      if (env_post_block_tap) {
        for (uint32_t i=0; i<frames; ++i) p->envelope.Next(output[i*2], output[i*2+1], 1);
      }
      for (uint32_t i=0; i<frames*2; ++i) output[i] *= 32768.f;
    } else if (env_post_block_tap) {
      for (uint32_t i=0; i<frames; ++i) p->envelope.Next(output[i*2] / 32768.f, output[i*2+1] / 32768.f, 1);
    }
  }
  return 1;
}

API int gr1_rings_process(void* context,const Params* cfg,uint32_t frames,const float* input,float* output) {
  auto* p=static_cast<Processor*>(context);
  if(!p || !cfg || !input || !output || frames>2048) return 0;
  if(!frames) return ProcessCore(context,cfg,frames,input,output);
  // Preserve the exact legacy call/partition when there is no graph activity.
  if(!p->graph.pending.load(std::memory_order_acquire) &&
      (!p->graph.active || !p->graph.active->enabled) && p->graph.level==1.f && p->graph.target==1.f) {
    p->graph_frame+=frames;
    return ProcessCore(context,cfg,frames,input,output);
  }
  int changed=0;
  for(uint32_t position=0;position<frames;) {
    // This64-sample control quantum continues across host callback boundaries.
    // In particular, reaching mute never waits an extra host buffer to adopt.
    if(p->graph_frame%64==0) p->graph.Adopt();
    const uint32_t count=std::min(frames-position,64-p->graph_frame%64);
    const Params* active=p->graph.active && p->graph.active->enabled?&p->graph.active->params:cfg;
    const float* in=input+position*2;float* out=output+position*2;
    float gains[64];const bool envelope=active->motion.envelope.enabled!=0;
    const bool fading=p->graph.level!=1.f || p->graph.target!=1.f;
    if(envelope && fading) for(uint32_t i=0;i<count;++i) gains[i]=p->graph.Advance();
    const int result=ProcessCore(context,active,count,in,out,envelope&&fading?gains:nullptr);
    if(!result) std::copy(in,in+count*2,out);
    changed|=result;
    if(!envelope && (p->graph.level!=1.f || p->graph.target!=1.f)) {
      for(uint32_t i=0;i<count;++i) {const float gain=p->graph.Advance();out[i*2]*=gain;out[i*2+1]*=gain;}
      changed=1;
    }
    p->graph_frame+=count;position+=count;
    p->graph.settled.store(!p->graph.active || !p->graph.active->settling,std::memory_order_release);
  }
  return changed;
}
API void gr1_graph_collect(void* context) {
  try {if(context) static_cast<Processor*>(context)->graph.Collect();}
  catch(...) { /* Retrying collection leaves active audio intact. */ }
}
API int gr1_graph_prepare(void* context,const Params* cfg,uint32_t enabled,
                         const GraphNodeConfig* nodes,uint32_t count,
                         const GraphRouteConfig* routes,uint32_t route_count) {
  if(!context || !cfg || (count && !nodes) || (route_count && !routes)) return -1;
  try {return static_cast<Processor*>(context)->graph.Prepare(*cfg,enabled!=0,nodes,count,routes,route_count);}
  catch(...) {return -1;}
}
API void gr1_post_mod_readback(void* context, float* values) {
  auto* p = static_cast<Processor*>(context);
  if (p && values) std::copy(p->post_effective, p->post_effective + gr1::kPostTargets, values);
}
API void gr1_post_fx_readback(void* context, float* meters) {
  auto* p=static_cast<Processor*>(context);
  if (!p || !meters) return;
  for (unsigned c=0; c<2; ++c) {
    const auto m=p->post.meter(c);
    meters[c*2]=m.gain; meters[c*2+1]=m.cutoff;
  }
}
API void gr1_rings_readback(void* context,float* cv,float* effective,uint32_t* triggers) {
  auto* p=static_cast<Processor*>(context);
  if(p) {std::copy(p->cv,p->cv+8,cv);std::copy(p->effective,p->effective+7,effective);
    triggers[0]=p->previous_gates;triggers[1]=p->path.external_strums();}
}
API void* gr1_motion_create(uint32_t rate) {
  if(rate!=44100 && rate!=48000) return nullptr;
  void* memory=std::calloc(1,sizeof(gr1_motion::Sources));
  if(!memory) return nullptr;
  auto* p=new(memory) gr1_motion::Sources;p->Init(rate);return p;
}
API void gr1_motion_destroy(void* context) {
  auto* p=static_cast<gr1_motion::Sources*>(context);
  if(p) {p->~Sources();std::free(p);}
}
API void gr1_motion_process(void* context,const gr1_motion::Settings* settings,uint32_t frames,float* cv,uint32_t* gates) {
  if(!context || !settings || !cv || frames>12000) return;
  auto* p=static_cast<gr1_motion::Sources*>(context);
  p->Configure(*settings);
  if(!frames && !settings->enabled) std::fill(cv,cv+8,0.f);
  for(uint32_t i=0;i<frames;++i) p->Next(cv);
  if(gates) *gates=settings->enabled & 2 ? p->gates() : 0;
}

// Resource accounting contains no callback inspection or mutable-state reads.
API void gr1_graph_stats(uint32_t* values) {
  if(values) {values[0]=graph_resources.load();values[1]=graph_plans.load();values[2]=graph_retirements.load();}
}

// Serialized control reads immutable latest-plan membership and atomic callback
// counters. It never inspects the callback's mutable active-plan pointer.
API uint32_t gr1_graph_node_frames(void* context,uint32_t id) {
  if(!context) return 0;
  const auto* latest=static_cast<Processor*>(context)->graph.latest;
  if(latest) for(const auto& n:latest->nodes) if(n.config.id==id) return n.resource->consumed.load(std::memory_order_relaxed);
  return 0;
}

API void gr1_envelope_readback(void* context,float* levels,uint32_t* status) {
  auto* p=static_cast<Processor*>(context);
  if(p && levels && status) {levels[0]=p->envelope.input;levels[1]=p->envelope.value;*status=p->envelope.status;}
}
