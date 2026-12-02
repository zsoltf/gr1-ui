// Consumer contracts for the audio-owned Envelope; no proprietary engine.
static void EnvelopeContracts() {
  const auto config=[](){auto cfg=Settings();auto& e=cfg.motion.envelope;e.enabled=1;e.attack=10;e.release=150;return cfg;};
  {
    auto cfg=config();auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);
    const float step[2]={32768,-32768};float out[2];
    for(unsigned n=0;n<441;++n) Process(p,cfg,step,out,1);
    assert(p->envelope.input==1 && std::abs(p->envelope.value-(1-std::exp(-1.)))<1e-5);
    const float attack=p->envelope.value;
    float block[2048];std::fill(block,block+2048,32768.f);float output[2048];
    for(unsigned n=0;n<12;++n) Process(p,cfg,block,output,1024);
    const float held=p->envelope.value;
    const float zero[2]={0,0};for(unsigned n=0;n<6615;++n)Process(p,cfg,zero,out,1);
    assert(std::abs(p->envelope.value-held*std::exp(-1.))<2e-5);
    std::printf("PASS measured Envelope Attack10ms/441samples=%.8f, Release150ms/6615samples=%.8f (held%.8f)\n",attack,p->envelope.value,held);
    cfg.motion.envelope.enabled=0;Process(p,cfg,step,out,1);assert(p->envelope.value==0&&p->envelope.input==0&&p->envelope.status==0);
    gr1_rings_destroy(p);
  }
  for(unsigned channel=0;channel<3;++channel) {
    auto cfg=config();cfg.motion.envelope.sensitivity=6.020599913f;
    auto* p=static_cast<Processor*>(gr1_rings_create());assert(p);float out[2];
    float in[2]={channel==1?0.f:16384.f,channel==0?0.f:-16384.f};
    for(unsigned n=0;n<441;++n)Process(p,cfg,in,out,1);
    assert(p->envelope.input==.5f && std::abs(p->envelope.value-(1-std::exp(-1.)))<1e-5);
    const auto value=p->envelope.value;Process(p,cfg,in,out,0);assert(p->envelope.value==value);
    gr1_rings_destroy(p);
  }
  std::puts("PASS stereo max-absolute detection: L-only/R-only/anti-phase, +6.0206dB sensitivity, empty callback inert");
  {
    auto cfg=config();cfg.enabled=1;cfg.motion.envelope.depths[1]=20;
    auto* p=static_cast<Processor*>(gr1_rings_create());float in[2]={16384,-16384},out[2];
    for(unsigned n=0;n<9;++n) {
      Process(p,cfg,in,out,1);
      if(n<8) assert(p->effective[1]==35.f);
    }
    const float prior=.5f*(1.f-std::exp(-8.f/441.f));
    assert(std::abs(p->effective[1]-(35.f+20.f*prior))<1e-5);
    assert(p->motion_frame==0);
    gr1_rings_destroy(p);
  }
  std::puts("PASS follower-only primary modulation retains8-sample cadence and consumes the preceding sample's detector, with Drift/Scatter clocks stopped");
  // Fixed primary Resonate taps refer to the actual mixed/raw/faded path.
  for(unsigned tap=2;tap<=4;++tap) {
    auto cfg=config();cfg.enabled=1;cfg.mix=.6f;cfg.width=.3f;cfg.motion.envelope.tap=tap;
    auto* p=static_cast<Processor*>(gr1_rings_create());float out[2];bool nonzero=false;
    for(unsigned n=0;n<12000;++n) {
      const float in[2]={std::sin(float(n)*.071f)*8000.f,std::cos(float(n)*.037f)*4000.f};Process(p,cfg,in,out,1);
      const auto raw=p->path.raw();
      const float expected=tap==2?std::max(std::abs(out[0]),std::abs(out[1]))/32768.f:std::abs((tap==3?raw.l:raw.r)*p->fade);
      assert(p->envelope.input==expected);nonzero|=expected!=0;
    }
    assert(nonzero);gr1_rings_destroy(p);
  }
  std::puts("PASS faithful fixed Resonate Mix/Out/Aux taps, including actual enabled fade and wet/raw stereo identity");
  {
    auto cfg=config();cfg.motion.envelope.tap=5;cfg.motion.envelope.node=9;
    auto* p=static_cast<Processor*>(gr1_rings_create());
    float before_input[2]={12000,-8000},before_output[2];Process(p,cfg,before_input,before_output,1);
    assert(p->envelope.status==2&&p->envelope.input==0); // Missing ID in an empty performance.
    auto node=Node(9,5);node.post.enabled=32;node.post.numberz_program=14;node.post.numberz_mix=1;
    auto upstream=Node(10,5);upstream.post=node.post;
    GraphNodeConfig analysis_nodes[]={node,upstream};
    GraphRouteConfig route[]={{0,0,10,0,1},{0,1,10,1,1},{10,0,9,0,1},{10,1,9,1,1}};
    cfg.motion.envelope.enabled=0;
    assert(gr1_graph_prepare(p,&cfg,1,analysis_nodes,2,route,4)==1);Warm(p,cfg);
    assert(!p->graph.active->final_reachable[0] && p->graph.active->nodes[0].resource->consumed==0);
    cfg.motion.envelope.enabled=1;
    assert(gr1_graph_prepare(p,&cfg,1,analysis_nodes,2,route,4)==1);Warm(p,cfg);
    float in[2]={12000,-8000},out[2];
    for(unsigned n=0;n<12000;++n){Process(p,cfg,in,out,1);assert(out[0]==0&&out[1]==0);}
    assert(p->envelope.status==1&&p->envelope.input>0&&p->envelope.value>0);
    assert(p->graph.active->nodes[0].resource->consumed>12000 && p->graph.active->nodes[1].resource->consumed>12000);
    gr1_graph_collect(p);
    // The stale selected ID cannot retarget a newly added node10.
    node=Node(10,5);assert(gr1_graph_prepare(p,&cfg,1,&node,1,nullptr,0)==1);Warm(p,cfg);
    assert(p->envelope.status==2&&p->envelope.input==0);
    const float prior=p->envelope.value;Process(p,cfg,in,out,1);assert(p->envelope.value<prior);
    gr1_graph_collect(p);assert(gr1_graph_prepare(p,&cfg,0,&node,1,nullptr,0)==1);Warm(p,cfg);
    assert(p->envelope.status==2); // Still missing, even though Fixed is selected.
    gr1_graph_collect(p);cfg.motion.envelope.node=10;assert(gr1_graph_prepare(p,&cfg,0,&node,1,nullptr,0)==1);Warm(p,cfg);
    assert(p->envelope.status==3&&p->envelope.input==0);
    gr1_rings_destroy(p);
  }
  std::puts("PASS analysis-only selected node and upstream processing without an audible output edge; Off stays suspended, stable missing ID releases, Fixed node tap unavailable");
  const auto causal=[&](unsigned partition,bool node_tap) {
    auto cfg=config();cfg.motion.envelope.tap=node_tap?5:1;cfg.motion.envelope.node=9;cfg.motion.envelope.depths[1]=20;
    auto* p=static_cast<Processor*>(gr1_rings_create());GraphNodeConfig nodes[]={Node(9,5),Node(10,5)};
    for(auto& n:nodes) {n.post.enabled=32;n.post.numberz_program=7;n.post.numberz_mix=.7f;n.post.numberz_pots[0]=.4f;}
    nodes[0].envelope_depths[0]=30;nodes[0].envelope_depths[3]=-40;
    GraphRouteConfig links[]={{0,0,9,0,1},{0,1,9,1,1},{0,0,10,0,1},{0,1,10,1,1},{9,0,0,0,1},{10,1,0,1,1}};
    assert(gr1_graph_prepare(p,&cfg,1,nodes,2,links,6)==1);
    std::vector<float> audio(16384*2);float input[4096],output[4096];
    double reference=0;const double a=-std::expm1(-1./441),r=-std::expm1(-1./6615);
    bool independent=false;
    for(unsigned at=0;at<16384;) {
      if(at==4096 || at==8192) {gr1_graph_collect(p);assert(gr1_graph_prepare(p,&cfg,at==8192,nodes,2,links,6)==1);}
      const unsigned end=at<4096?4096:at<8192?8192:16384;
      const unsigned frames=std::min(partition,end-at);
      for(unsigned n=0;n<frames;++n){input[n*2]=std::sin(float(at+n)*.071f)*8000;input[n*2+1]=std::cos(float(at+n)*.031f)*4000;}
      Process(p,cfg,input,output,frames);std::copy(output,output+frames*2,audio.data()+at*2);
      if(!node_tap) for(unsigned n=0;n<frames;++n) {const double target=std::max(std::abs(output[n*2]),std::abs(output[n*2+1]))/32768.;reference+=(target-reference)*(target>reference?a:r);}
      if(!node_tap) assert(std::abs(reference-p->envelope.value)<1e-5);
      if(p->graph.active&&p->graph.active->enabled) {
        const auto& v=p->graph.active->nodes;
        if(v.size()==2&&v[0].resource->consumed>1000) {independent|=v[0].effective[0]!=40.f;assert(v[1].effective[0]==40.f);}
      }
      at+=frames;gr1_graph_collect(p);
    }
    assert(independent);assert(!allocations&&!frees&&!locks);gr1_rings_destroy(p);return audio;
  };
  for(bool node:{false,true}) {const auto sample=causal(1,node);for(unsigned part:{73u,128u,2048u})assert(sample==causal(part,node));}
  std::puts("PASS causal Output/node self-modulation and independent same-program destination controls: exact1/73/128/2048 PCM through Matrix/Fixed transitions; Output detector matches independently decoded final faded PCM");
  // An Envelope-only all-off callback must leave the legacy source history in
  // the same state as the old bypass callback, including the later source start.
  const auto clocks=[&](bool follower) {
    auto cfg=Settings();auto* p=static_cast<Processor*>(gr1_rings_create());float input[256]={},out[256];
    for(unsigned n=0;n<10;++n) {
      cfg.motion.envelope.enabled=follower&&(n&1);cfg.motion.envelope.attack=10;cfg.motion.envelope.release=150;
      Process(p,cfg,input,out,128);assert(!p->motion_running&&p->motion_frame==0);
    }
    cfg.motion.envelope.enabled=0;cfg.enabled=1;cfg.motion.settings=gr1_motion::Settings::Default();cfg.motion.settings.enabled=3;
    std::vector<float> cv;
    for(unsigned n=0;n<1000;++n) {Process(p,cfg,input,out,73);cv.insert(cv.end(),p->cv,p->cv+8);}
    gr1_rings_destroy(p);return cv;
  };
  assert(clocks(false)==clocks(true));
  std::puts("PASS Envelope-only enable/disable leaves old source running/history/clock eligibility unchanged; later Drift/Scatter sequence exact");
}
