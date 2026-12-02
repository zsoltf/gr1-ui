// Feasibility measurement only: public DSP, no engine, audio or installation.
#include "path.h"
#undef LUT_SINE
#undef LUT_SINE_SIZE
#include "motion.h"
#include "stmlib/dsp/filter.h"
#include <cstdio>
#include <time.h>

namespace {
using gr1_rings::Stereo;
gr1_rings::Path a, b;
gr1_motion::Sources motion;
stmlib::Svf filter[2];
Stereo input[256], output[256], previous_a, previous_b, previous_filter;
// Sources: dry L/R, A Out/Aux, B Out/Aux, filter L/R.
// Destinations: A input, B input, filter L/R, master L/R.
// Quiet cross-feedback exercises a causal route, not arbitrary-loop safety.
volatile float matrix[6][8] = {
    {.45f,.45f,0,0,.04f,.04f,.02f,.02f},
    {.45f,.45f,.04f,.04f,0,0,.02f,.02f},
    {0,0,.25f,0,.25f,0,0,0}, {0,0,0,.25f,0,.25f,0,0},
    {.1f,0,.35f,0,.35f,0,.2f,0}, {0,.1f,0,.35f,0,.35f,0,.2f}};
double elapsed(timespec last, timespec first) {
  return last.tv_sec-first.tv_sec+(last.tv_nsec-first.tv_nsec)*1e-9;
}
void process(int topology, bool sources) {
  float cv[8];
  for (int i=0;i<256;++i) {
    if (sources) motion.Next(cv);
    Stereo ain=input[i], bin=input[i], fout={}, out_a={}, out_b={};
    if (topology==2) {
      const float s[8]={input[i].l,input[i].r,previous_a.l,previous_a.r,
        previous_b.l,previous_b.r,previous_filter.l,previous_filter.r};
      float d[6]={};
      for(int dst=0;dst<6;++dst)
        for(int src=0;src<8;++src) d[dst]+=matrix[dst][src]*s[src];
      ain={d[0],d[0]};bin={d[1],d[1]};
      fout={filter[0].Process<stmlib::FILTER_MODE_LOW_PASS>(d[2]),
            filter[1].Process<stmlib::FILTER_MODE_LOW_PASS>(d[3])};
      output[i]={d[4],d[5]};
    }
    a.Process(&ain,&out_a,1);
    if(topology) b.Process(&bin,&out_b,1);
    if(topology==0) output[i]=out_a;
    if(topology==1) output[i]={(out_a.l+out_b.l)*.5f,(out_a.r+out_b.r)*.5f};
    previous_a=out_a;previous_b=out_b;previous_filter=fout;
  }
}
}
int main() {
  int failures=0,cases=0;
  volatile double checksum=0;
  for(int model=0;model<3;++model) for(int voices : {1,4})
    for(bool sources : {false,true}) for(int topology=0;topology<3;++topology) {
      a.Init(44100,model,voices,false);b.Init(44100,model,voices,false);
      a.SetMix(1,false);b.SetMix(1,false);
      a.SetWidth(1);b.SetWidth(1);
      rings::Patch patch={.35f,.65f,.7f,.3f};
      b.Configure(model,voices,55,patch);
      motion.Init(44100);
      for(auto& f:filter) {f.Init();f.set_f_q<stmlib::FREQUENCY_ACCURATE>(1500.f/44100,3.f);}
      previous_a={};previous_b={};previous_filter={};
      // Deterministic excitation is prepared outside timing.
      for(int i=0;i<256;++i) input[i]={float(.05*std::sin(.071*i)),float(.04*std::sin(.113*i))};
      for(int warm=0;warm<16;++warm) process(topology,sources);
      double timing[96],peak=0;
      timespec begin,end;
      clock_gettime(CLOCK_PROCESS_CPUTIME_ID,&begin);
      for(int callback=0;callback<96;++callback) {
        timespec start,finish;
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID,&start);
        process(topology,sources);
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID,&finish);
        timing[callback]=elapsed(finish,start)*1e6;
        for(auto f:output) for(float v:{f.l,f.r}) {
          if(!std::isfinite(v)) ++failures;
          checksum+=v;peak=std::max(peak,double(std::abs(v)));
        }
      }
      clock_gettime(CLOCK_PROCESS_CPUTIME_ID,&end);
      std::sort(timing,timing+96);
      if(a.missed() || (topology && b.missed()) || peak<1e-9) ++failures;
      std::printf("{\"topology\":%d,\"model\":%d,\"voices\":%d,\"sources\":%s,\"frames\":24576,\"cpu_percent\":%.4f,\"callback_p99_us\":%.3f,\"callback_max_us\":%.3f,\"peak\":%.6f,\"failures\":%d}\n",topology,model,voices,sources?"true":"false",elapsed(end,begin)/(24576./44100)*100,timing[95],timing[95],peak,failures);
      std::fflush(stdout);++cases;
    }
  std::printf("{\"cases\":%d,\"failures\":%d,\"audio_opened\":false,\"checksum\":%.6f}\n",cases,failures,checksum);
  return failures?1:0;
}
