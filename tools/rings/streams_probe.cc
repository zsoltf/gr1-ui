// Silent stereo exercise of the production-intended Streams adapter.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <time.h>
#include "streams_adapter.h"

namespace {
void Require(bool valid, const char* message) {
  if (!valid) { std::fprintf(stderr, "FAIL: %s\n", message); std::exit(1); }
}
// Probe-only ownership using libc, matching the existing old-sysroot probes.
class Buffer {
 public:
  explicit Buffer(size_t count, float value=0.0f) : count_(count) {
    data_=static_cast<float*>(std::calloc(count,sizeof(float)));
    Require(data_!=nullptr,"probe allocation");
    if(value!=0.0f)for(size_t i=0;i<count;++i)data_[i]=value;
  }
  Buffer(const Buffer& other):Buffer(other.count_) { std::memcpy(data_,other.data_,count_*sizeof(float)); }
  Buffer(Buffer&& other) noexcept:count_(other.count_),data_(other.data_) { other.data_=nullptr; }
  Buffer& operator=(const Buffer&)=delete;
  ~Buffer(){std::free(data_);}
  size_t size()const{return count_;}
  float* data(){return data_;}
  const float* data()const{return data_;}
  float& operator[](size_t n){return data_[n];}
  const float& operator[](size_t n)const{return data_[n];}
  float* begin(){return data_;}
  float* end(){return data_+count_;}
 private:
  size_t count_;float* data_;
};
gr1::Streams::Settings Config(unsigned mode) {
  gr1::Streams::Settings s;
  s.mode = static_cast<gr1::Streams::Mode>(mode);
  s.bypass = false;
  s.curve = mode == 0 ? 1.0f : 0.0f;
  s.amount = mode == 0 ? 0.25f : 0.75f;
  return s;
}
Buffer Render(const Buffer& input, unsigned mode, size_t block,
              float excite_gain=1.f, bool linked=false) {
  gr1::Streams p; p.Init();
  auto settings = Config(mode); settings.excite_gain=excite_gain;
  int32_t globals[4]={6554,32768,49151,16384};
  Require(p.Configure(0, settings,linked?globals:nullptr) &&
      p.Configure(1, settings,linked?globals:nullptr), "valid stereo configuration");
  auto output = input;
  const size_t frames = input.size()/2;
  for (size_t n=0;n<frames;n+=block) p.Process(output.data()+2*n,std::min(block,frames-n));
  Require(p.clock_ticks() == (uint64_t(frames)*31089)/44100, "original controller rate across buffers");
  return output;
}
void Contracts() {
  // A normal quiet digital source must excite the gated modes without making
  // its audio input louder. Compare energy, not merely nonzero samples.
  Buffer quiet(44100*2*3);
  for(size_t n=0;n<quiet.size()/2;++n) {
    quiet[n*2]=.03f*std::sin(6.2831853f*220.f*n/44100.f);
    quiet[n*2+1]=.03f*std::sin(6.2831853f*731.f*n/44100.f);
  }
  auto energy=[](const Buffer& b){double e=0;for(size_t n=8820;n<b.size();++n)e+=double(b[n])*b[n];return e;};
  for(unsigned mode=0;mode<3;++mode) {
    auto reference=Render(quiet,mode,128);
    auto sensitive=Render(quiet,mode,128,std::pow(10.f,24.f/20.f));
    if(mode==0) Require(std::memcmp(reference.data(),sensitive.data(),quiet.size()*sizeof(float))==0,
        "EXCITE sensitivity never changes compressor audio");
    else {
      Require(energy(sensitive)>energy(quiet)*.20,"quiet audio opens gated modes at +24dB sensitivity");
      Require(energy(sensitive)>energy(reference)*4.,"sensitivity repairs substantial gated-mode attenuation");
      for(float v:sensitive)Require(std::isfinite(v)&&std::abs(v)<.031f,
          "excitation boost does not amplify the audio path");
    }
    for(bool linked:{false,true}) {
      auto whole=Render(quiet,mode,44100,63.095734f,linked);
      auto split=Render(quiet,mode,7,63.095734f,linked);
      Require(std::memcmp(whole.data(),split.data(),whole.size()*sizeof(float))==0,
          "sensitivity slew and linked controls are partition independent");
      auto left=quiet;for(size_t n=0;n<left.size()/2;++n)left[n*2+1]=0.f;
      auto isolated=Render(left,mode,128,63.095734f,linked);
      for(size_t n=0;n<isolated.size()/2;++n) {
        Require(isolated[n*2+1]==0.f,"linked controls never create right audio");
        Require(isolated[n*2]==whole[n*2],"linked controls never couple channel detectors");
      }
    }
  }
  for(unsigned mode=0;mode<3;++mode) {
    gr1::Streams muted;muted.Init();auto s=Config(mode);s.level=0.0f;
    Require(muted.Configure(0,s)&&muted.Configure(1,s),"initial muted settings");
    float first[2]={1.0f,1.0f};muted.Process(first,1);
    Require(first[0]==0.0f&&first[1]==0.0f,"Level zero mutes before the first controller tick");
  }
  Buffer input(44100*2);
  for (size_t n=0;n<input.size();++n) input[n] = std::sin(float(n)*0.071f)*0.8f;
  input[0] = -0.0f;
  gr1::Streams bypass; bypass.Init();
  auto output = input; bypass.Process(output.data(),output.size()/2);
  Require(std::memcmp(input.data(),output.data(),input.size()*sizeof(float))==0,"default bypass is bit-exact stereo");
  for (unsigned mode=0;mode<3;++mode) {
    auto full = Render(input,mode,44100);
    for (size_t block : {size_t(1),size_t(7),size_t(128),size_t(257)}) {
      auto split = Render(input,mode,block);
      Require(std::memcmp(full.data(),split.data(),full.size()*sizeof(float))==0,"arbitrary callback partition preserves samples");
    }
    auto one_side = input;
    for (size_t n=0;n<one_side.size()/2;++n) one_side[n*2+1] = 0.0f;
    auto isolated = Render(one_side,mode,128);
    for (size_t n=0;n<isolated.size()/2;++n) {
      Require(isolated[n*2+1]==0.0f,"left input never generates right audio");
      Require(isolated[n*2]==full[n*2],"right input never changes left dynamics");
    }
  }
  // Independent steady DC oracle: original threshold is 2^-2.5, ratio LUT
  // entry floor(256/(1+24*(127/256)^2)) =37, with no makeup at Amount=.25.
  for (float amplitude : {0.05f,0.25f,0.8f}) {
    auto dc=Render(Buffer(44100*2,amplitude),0,128);
    const double threshold=std::pow(2.0,-2.5);
    const double expected=amplitude<=threshold ? amplitude : threshold*std::pow(amplitude/threshold,37.0/256.0);
    Require(std::abs(dc[dc.size()-2]-expected)<expected*0.035,"compressor follows upstream static transfer curve");
    std::printf("compressor_dc input=%.3f actual=%.6f expected=%.6f\n",amplitude,dc[dc.size()-2],expected);
  }
  for (unsigned mode=0;mode<3;++mode) for (float shape : {0.0f,0.5f,1.0f}) for (float amount : {0.0f,0.5f,1.0f}) {
    gr1::Streams p; p.Init(); auto s=Config(mode);s.shape=shape;s.amount=amount;s.level=2.0f;
    Require(p.Configure(0,s)&&p.Configure(1,s),"parameter endpoints configure");
    auto signal=input;
    p.Process(signal.data(),signal.size()/2);
    for(float v:signal)Require(std::isfinite(v)&&std::abs(v)<=20.01f,"finite bounded endpoint audio");
  }
  std::puts("streams_contracts bypass=exact stereo=independent buffers=exact control_rate=31089 static_curve=pass endpoints=27 audio_device=none");
}
}  // namespace

double Clock() {
  timespec t{};Require(clock_gettime(CLOCK_THREAD_CPUTIME_ID,&t)==0,"thread CPU clock");
  return double(t.tv_sec)+double(t.tv_nsec)*1e-9;
}
void Barrier(float* p) { asm volatile("" : : "r"(p) : "memory"); }
void Timing() {
  constexpr unsigned blocks=2400,frames=128;
  for(unsigned mode=0;mode<3;++mode)for(bool silence:{false,true}) {
    gr1::Streams p;p.Init();const auto s=Config(mode);Require(p.Configure(0,s)&&p.Configure(1,s),"timing settings");
    std::array<float,frames*2> source{},audio{};
    if(!silence)for(unsigned n=0;n<source.size();++n)source[n]=std::sin(float(n)*.11f)*.7f;
    std::array<double,blocks> times{};
    double checksum=0.0;
    for(unsigned n=0;n<blocks+256;++n){
      audio=source;Barrier(audio.data());const double begin=Clock();p.Process(audio.data(),frames);Barrier(audio.data());const double elapsed=Clock()-begin;
      checksum+=audio[(n*13)%audio.size()];
      if(n>=256)times[n-256]=elapsed;
    }
    double sum=0;for(double t:times)sum+=t;
    std::sort(times.begin(),times.end());
    std::printf("streams_timing mode=%u silence=%u block=%u simulated_s=%.3f cpu_pct=%.4f cpu_us_p50=%.3f cpu_us_p95=%.3f cpu_us_max=%.3f checksum=%.6g\n",mode,unsigned(silence),frames,double(blocks)*frames/44100.,sum/(double(blocks)*frames/44100.)*100.,times[blocks/2]*1e6,times[blocks*95/100]*1e6,times.back()*1e6,checksum);
  }
}

int main(int argc,char**argv) {
  if(argc==2&&std::strcmp(argv[1],"--timing")==0){Timing();return 0;}
  Contracts();
  constexpr size_t frames = 44100 * 3;
  constexpr float tau = 6.283185307179586f;
  for (unsigned mode = 0; mode < 3; ++mode) {
    gr1::Streams streams;
    streams.Init();
    gr1::Streams::Settings s;
    s.mode = static_cast<gr1::Streams::Mode>(mode);
    s.bypass = false;
    s.curve = mode == 0 ? 1.0f : 0.0f;
    s.amount = mode == 0 ? 0.25f : 0.75f;
    if (!streams.Configure(0, s) || !streams.Configure(1, s)) return 2;
    Buffer audio(frames * 2);
    for (size_t n = 0; n < frames; ++n) {
      const float t = static_cast<float>(n) / 44100.0f;
      const float env = n % 22050 < 11025 ? 0.8f : 0.05f;
      audio[n*2] = env * std::sin(tau * 440.0f * t);
      audio[n*2+1] = 0.4f * env * std::sin(tau * 731.0f * t);
    }
    for (size_t n = 0; n < frames; n += 128) streams.Process(audio.data() + n*2, std::min(size_t(128), frames-n));
    double energy[2] = {}; float peak[2] = {};
    for (size_t n = 0; n < frames; ++n) for (unsigned c=0;c<2;++c) {
      const float v = audio[n*2+c];
      if (!std::isfinite(v)) return 3;
      energy[c] += double(v)*v; peak[c] = std::max(peak[c],std::abs(v));
    }
    const auto l=streams.meter(0), r=streams.meter(1);
    std::printf("mode=%u frames=%zu L_rms=%.6f R_rms=%.6f L_peak=%.6f R_peak=%.6f L_gain=%.6f R_gain=%.6f L_cutoff=%.3f R_cutoff=%.3f\n",mode,frames,std::sqrt(energy[0]/frames),std::sqrt(energy[1]/frames),peak[0],peak[1],l.gain,r.gain,l.cutoff,r.cutoff);
  }
}
