// Silent consumer of the exact callback-intended chain; no engine/audio device.
#include "post_fx.h"
#include <cstdio>
#include <cstdlib>
#include <time.h>

namespace {
void Require(bool ok, const char* why) {
  if (!ok) { std::fprintf(stderr, "FAIL: %s\n", why); std::exit(1); }
}
struct Audio {
  size_t frames; float* data;
  explicit Audio(size_t n):frames(n),data(static_cast<float*>(std::calloc(n * 2, sizeof(float)))) { Require(data, "audio allocation"); }
  Audio(const Audio& other):Audio(other.frames) { std::memcpy(data, other.data, frames * 2 * sizeof(float)); }
  ~Audio() { std::free(data); }
};
struct Owner {
  gr1::PostFx* p;
  Owner() { void* m = std::calloc(1, sizeof(gr1::PostFx)); Require(m, "processor allocation"); p = new(m) gr1::PostFx; p->Init(); }
  ~Owner() { p->~PostFx(); std::free(p); }
};
void Process(gr1::PostFx& p, Audio& a, size_t block) {
  for (size_t n = 0; n < a.frames; n += block) p.Process(a.data + 2 * n, std::min(block, a.frames - n));
}
double Clock() { timespec t{}; Require(clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t) == 0, "CPU clock"); return t.tv_sec + t.tv_nsec * 1e-9; }
void Barrier(float* p) { asm volatile("" : : "r"(p) : "memory"); }
void ReverbMixContract() {
  Owner dry, wet, moving, split;
  gr1::PostSettings cfg; cfg.enabled = 8; cfg.reverb_mix = 0.f;
  dry.p->Configure(cfg); moving.p->Configure(cfg); split.p->Configure(cfg);
  cfg.reverb_mix = 1.f; wet.p->Configure(cfg);
  Audio warm(22050);
  for (size_t n = 0; n < warm.frames; ++n) {
    warm.data[n*2] = .3f * std::sin(float(n) * .031f) + .1f;
    warm.data[n*2+1] = .2f * std::sin(float(n) * .047f) - .05f;
  }
  for (auto* processor : {dry.p, wet.p, moving.p, split.p}) {
    auto input = warm; Process(*processor, input, 127);
  }
  moving.p->Configure(cfg); split.p->Configure(cfg);
  Audio input(1024);
  for (size_t n = 0; n < input.frames; ++n) {
    input.data[n*2] = .3f * std::sin(float(n+22050) * .031f) + .1f;
    input.data[n*2+1] = .2f * std::sin(float(n+22050) * .047f) - .05f;
  }
  auto d = input, w = input, actual = input, partitioned = input;
  Process(*dry.p, d, 128); Process(*wet.p, w, 128);
  Process(*moving.p, actual, actual.frames); Process(*split.p, partitioned, 7);
  Require(std::memcmp(actual.data, partitioned.data, actual.frames*8) == 0,
          "Reverb Mix edits preserve arbitrary block partition equality");
  float start_delta = 0, full_delta = 0;
  for (unsigned side = 0; side < 2; ++side) {
    start_delta = std::max(start_delta, std::abs(actual.data[side]-d.data[side]));
    full_delta = std::max(full_delta, std::abs(w.data[side]-d.data[side]));
  }
  Require(full_delta > .01f, "mix oracle distinguishes dry and wet signals");
  Require(start_delta < full_delta * .002f + .000001f,
          "Reverb Mix changes start with a ramp rather than a full dry/wet jump");
  for (size_t n = 0; n < actual.frames; ++n) {
    const float amount = std::min(1.f, float(n+1) / 882.f);
    for (unsigned side = 0; side < 2; ++side) {
      const size_t at = n*2+side;
      const float expected = d.data[at] + amount * (w.data[at]-d.data[at]);
      Require(std::abs(actual.data[at]-expected) < .00002f,
              "Reverb Mix follows an independent 20ms dry/wet ramp oracle");
      if (n >= 900) Require(actual.data[at] == w.data[at], "ramp settles to exact wet output");
    }
  }
  std::printf("reverb_mix_ramp start_delta=%.9g full_step=%.9g duration_ms=20 partitions=exact\n",start_delta,full_delta);
}

void Contracts() {
  Audio source(44100 * 2);
  for (size_t n = 0; n < source.frames; ++n) {
    source.data[n*2] = .6f * std::sin(float(n) * .071f);
    source.data[n*2+1] = .3f * std::sin(float(n) * .093f);
  }
  source.data[0] = -0.f;
  { Owner p; auto dry = source; Process(*p.p, dry, 127);
    Require(!p.p->active(), "default effects off");
    Require(std::memcmp(dry.data, source.data, source.frames * 8) == 0, "all-off bit-exact dry including negative zero"); }
  for (unsigned noise_mode = 0; noise_mode < 2; ++noise_mode) for (unsigned mode = 0; mode < 3; ++mode) {
    gr1::PostSettings cfg; cfg.enabled = 31; cfg.mode[0] = cfg.mode[1] = mode; cfg.noise = .2f;
    cfg.noise_filter = noise_mode;
    Owner full; Require(full.p->Configure(cfg), "valid full chain settings"); auto expected = source; Process(*full.p, expected, expected.frames);
    for (size_t block : {size_t(1), size_t(7), size_t(128), size_t(257)}) {
      Owner split; split.p->Configure(cfg); auto actual = source; Process(*split.p, actual, block);
      Require(std::memcmp(actual.data, expected.data, actual.frames * 8) == 0, "whole-chain arbitrary partition equality");
    }
    double delta = 0;
    for (size_t n = 0; n < source.frames * 2; ++n) {
      Require(std::isfinite(expected.data[n]) && std::abs(expected.data[n]) < 20.f, "finite bounded full-chain output");
      delta += std::abs(expected.data[n] - source.data[n]);
    }
    Require(delta > 1., "enabled effects actually alter audio");
    cfg.enabled = 0; Require(full.p->Configure(cfg), "disable stages"); Audio tail(4410); Process(*full.p, tail, 128);
    Require(!full.p->active(), "five-ms bypass ramp completes"); auto dry = source; Process(*full.p, dry, 128);
    Require(std::memcmp(dry.data, source.data, source.frames * 8) == 0, "all-off returns to exact dry");
  }
  for (unsigned mask : {1u, 2u, 4u, 7u, 16u, 23u}) {
    Owner p; gr1::PostSettings cfg; cfg.enabled = mask; p.p->Configure(cfg);
    Audio one_side(source); for (size_t n = 0; n < one_side.frames; ++n) one_side.data[n*2+1] = 0;
    Process(*p.p, one_side, 128);
    for (size_t n = 0; n < one_side.frames; ++n) Require(one_side.data[n*2+1] == 0, "Streams/drive/delay preserve separate stereo channels");
  }
  { Owner low, high; gr1::PostSettings cfg; cfg.enabled = 2; cfg.drive = 0; cfg.noise = 1;
    cfg.noise_hz = 400; Require(low.p->Configure(cfg), "noise low-pass setting");
    cfg.noise_hz = 12000; Require(high.p->Configure(cfg), "noise high-cutoff setting");
    Audio dark(44100), bright(44100); Process(*low.p, dark, 127); Process(*high.p, bright, 257);
    double dark_difference=0, bright_difference=0;
    for(size_t n=4410;n<dark.frames;++n) for(unsigned c=0;c<2;++c) {
      const double a=dark.data[n*2+c]-dark.data[(n-1)*2+c];
      const double b=bright.data[n*2+c]-bright.data[(n-1)*2+c];
      dark_difference+=a*a;bright_difference+=b*b;
    }
    Require(dark_difference>0 && dark_difference<bright_difference*.01, "noise cutoff removes high-frequency energy");
    cfg.noise_hz=NAN;Require(!high.p->Configure(cfg),"invalid noise cutoff rejected");
  }
  for (unsigned mode = 0; mode < 2; ++mode) { Owner low, high; gr1::PostSettings cfg; cfg.enabled=2;cfg.noise=0;cfg.noise_filter=mode;
    cfg.noise_hz=40;low.p->Configure(cfg);cfg.noise_hz=12000;high.p->Configure(cfg);
    Audio a(source),b(source);Process(*low.p,a,128);Process(*high.p,b,128);
    Require(std::memcmp(a.data,b.data,source.frames*8)==0,"noise filter leaves driven input unchanged when noise is zero");
    cfg.noise_filter=2;Require(!high.p->Configure(cfg),"invalid noise filter mode rejected");
  }
  { Owner p; gr1::PostSettings cfg; cfg.enabled = 4; cfg.delay_ms = 100; cfg.feedback = .5f; cfg.delay_mix = 1;
    p.p->Configure(cfg); Audio warm(44100); Process(*p.p, warm, 128);
    Audio impulse(15000); impulse.data[0] = .5f; Process(*p.p, impulse, 128);
    size_t first = impulse.frames;
    for (size_t n = 0; n < impulse.frames; ++n) if (std::abs(impulse.data[2*n]) > .01f) { first = n; break; }
    Require(first >= 4409 && first <= 4411, "100ms delay at exact host clock");
    Require(std::abs(impulse.data[first*2] - .5f) < .01f, "first delay echo amplitude");
    Require(std::abs(impulse.data[first*4] - .25f) < .01f, "delay feedback echo amplitude");
  }
  { Owner p; gr1::PostSettings cfg; cfg.enabled = 8; cfg.reverb_mix = 1; p.p->Configure(cfg);
    Audio warm(1000); Process(*p.p, warm, 128);
    for (size_t n = 0; n < warm.frames*2; ++n) Require(warm.data[n] == 0, "reverb silent before excitation");
    Audio impulse(44100*3); impulse.data[0] = .5f; Process(*p.p, impulse, 128);
    double l = 0, r = 0, tail = 0;
    for (size_t n = 0; n < impulse.frames; ++n) { l += std::abs(impulse.data[2*n]); r += std::abs(impulse.data[2*n+1]); if (n > 4410) tail += std::abs(impulse.data[2*n]); }
    Require(l > .01 && r > .01 && tail > .01, "original stereo reverb produces a sustained tail");
  }
  // Independent steady sine oracle: one normalized band peaks at 1/3 gain.
  for (float frequency : {40.f, 700.f, 12000.f}) for (float resonance : {0.f, 1.f}) {
    Owner p; gr1::PostSettings cfg; cfg.enabled=16; cfg.band_mix=1;
    cfg.frequency[0]=frequency;cfg.resonance[0]=resonance;cfg.band_level[1]=cfg.band_level[2]=0;
    Require(p.p->Configure(cfg), "band settings"); Audio tone(44100*4);
    for(size_t n=0;n<tone.frames;++n)tone.data[n*2]=.25f*std::sin(6.283185307179586*frequency*n/44100.);
    Process(*p.p,tone,127);double power=0;
    for(size_t n=44100*3;n<tone.frames;++n){power+=tone.data[n*2]*tone.data[n*2];Require(tone.data[n*2+1]==0,"Bands stereo separation");}
    const double rms=std::sqrt(power/44100.);
    Require(std::abs(rms-(.25/std::sqrt(2.)/3.))<.001,"band center frequency and unity-normalized resonance");
  }
  { Owner p; gr1::PostSettings cfg; cfg.enabled=16;Audio sweep(44100);
    for(size_t n=0;n<sweep.frames;n+=17){for(unsigned b=0;b<3;++b){cfg.frequency[b]=n%34?40.f:12000.f;cfg.resonance[b]=n%51?1.f:0.f;cfg.band_level[b]=n%68?1.f:0.f;}
      Require(p.p->Configure(cfg),"band endpoint edits");for(size_t i=n;i<std::min(sweep.frames,n+17);++i){sweep.data[i*2]=.25f;sweep.data[i*2+1]=-.125f;}
      p.p->Process(sweep.data+n*2,std::min(size_t(17),sweep.frames-n));}
    for(size_t n=0;n<sweep.frames*2;++n)Require(std::isfinite(sweep.data[n])&&std::abs(sweep.data[n])<2.f,"band edited extremes stay finite/bounded");
    cfg.frequency[0]=NAN;Require(!p.p->Configure(cfg),"invalid band data rejected");
  }
  { Owner chain,streams,bands,drive;gr1::PostSettings cfg;cfg.enabled=19;cfg.noise=.2f;chain.p->Configure(cfg);
    cfg.enabled=1;streams.p->Configure(cfg);cfg.enabled=16;bands.p->Configure(cfg);cfg.enabled=2;drive.p->Configure(cfg);
    Audio actual(source),expected(source);Process(*chain.p,actual,128);Process(*streams.p,expected,128);Process(*bands.p,expected,128);Process(*drive.p,expected,128);
    Require(std::memcmp(actual.data,expected.data,source.frames*8)==0,"Streams -> Bands -> Grime exact composition order");
  }
  ReverbMixContract();
  std::puts("postfx_contracts bypass=exact modes=3 stereo=independent-before-reverb partitions=exact delay_clock=pass echoes=pass reverb_tail=pass audio_device=none");
}
void Timing() {
  constexpr unsigned blocks = 1200, frames = 128;
  for (unsigned mask : {1u, 2u, 4u, 8u, 16u, 31u}) for (bool silence : {false, true}) {
    Owner p; gr1::PostSettings cfg; cfg.enabled = mask; p.p->Configure(cfg);
    float source[frames*2]{}, audio[frames*2]; double times[blocks], sum = 0, checksum = 0;
    if (!silence) for (unsigned n = 0; n < frames*2; ++n) source[n] = .5f * std::sin(float(n) * .11f);
    for (unsigned n = 0; n < blocks + 256; ++n) {
      std::memcpy(audio, source, sizeof(audio)); Barrier(audio); const double start = Clock(); p.p->Process(audio, frames); Barrier(audio); const double elapsed = Clock() - start;
      checksum += audio[(n * 13) % (frames*2)]; if (n >= 256) { times[n-256] = elapsed; sum += elapsed; }
    }
    std::sort(times, times + blocks);
    std::printf("postfx_timing mask=%u silence=%u cpu_pct=%.4f p95_us=%.3f max_us=%.3f checksum=%.6g\n", mask, unsigned(silence), sum/(double(blocks)*frames/44100.)*100., times[blocks*95/100]*1e6, times[blocks-1]*1e6, checksum);
  }
}
}
int main(int argc, char** argv) { if (argc == 2 && !std::strcmp(argv[1], "--timing")) Timing(); else Contracts(); }
