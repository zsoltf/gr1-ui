// Silent end-to-end PCM path exercise; no vendor library or audio backend.
#include "path.h"
#include "processor.cc"
#include "stmlib/utils/random.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <time.h>

using gr1_rings::Path;
using gr1_rings::Stereo;
namespace {
Path path, reference;
// Harness fixtures are static too, avoiding a target C++ heap/runtime ABI.
struct Samples {
  Stereo frames[192000];
  size_t count;
  void resize(size_t n) {
    count = n;
    std::fill(frames, frames + n, Stereo{});
  }
  Stereo *data() { return frames; }
  const Stereo *data() const { return frames; }
  size_t size() const { return count; }
  Stereo *begin() { return frames; }
  Stereo *end() { return frames + count; }
  Stereo &operator[](int n) { return frames[n]; }
  const Stereo &operator[](int n) const { return frames[n]; }
  Samples &operator=(const Samples &other) {
    count = other.count;
    std::memcpy(frames, other.frames, count * sizeof(Stereo));
    return *this;
  }
} input, result, comparison;
int failures = 0;
void check(bool condition, const char *message) {
  if (!condition) {
    fprintf(stderr, "FAIL: %s\n", message);
    ++failures;
  }
}
double seconds(timespec a, timespec b) {
  return (a.tv_sec - b.tv_sec) + (a.tv_nsec - b.tv_nsec) * 1e-9;
}
// Durable phase records are flushed so a stopped run retains its evidence.
class Phase {
public:
  Phase(int rate, const char *name) : rate_(rate), name_(nullptr) {
    Next(name);
  }
  ~Phase() { Finish(); }
  void Next(const char *name) {
    Finish();
    name_ = name;
    printf("{\"event\":\"phase_start\",\"phase\":\"%s\",\"rate\":%d}\n", name_,
           rate_);
    fflush(stdout);
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_);
    clock_gettime(CLOCK_MONOTONIC, &wall_);
  }
  void Finish() {
    if (!name_)
      return;
    timespec cpu, wall;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu);
    clock_gettime(CLOCK_MONOTONIC, &wall);
    printf("{\"event\":\"phase_end\",\"phase\":\"%s\",\"rate\":%d,\"cpu_"
           "seconds\":%.9f,\"wall_seconds\":%.9f}\n",
           name_, rate_, seconds(cpu, cpu_), seconds(wall, wall_));
    fflush(stdout);
    name_ = nullptr;
  }

private:
  int rate_;
  const char *name_;
  timespec cpu_, wall_;
};
void init(Path &p, int rate, int model = 0, int voices = 1,
          bool internal = false, bool identity = false) {
  check(p.Init(rate, model, voices, internal, identity), "path init");
  stmlib::Random::Seed(0x12345678);
}
void write(const char *directory, const char *name, int rate,
           const Samples &samples) {
  if (!directory)
    return;
  char filename[4096];
  int n = snprintf(filename, sizeof(filename), "%s/%d-%s.f32", directory, rate,
                   name);
  if (n < 0 || n >= int(sizeof(filename))) {
    check(false, "path length");
    return;
  }
  FILE *f = fopen(filename, "wbx");
  if (!f) {
    perror(filename);
    check(false, "create new PCM file");
    return;
  }
  check(fwrite(samples.data(), sizeof(Stereo), samples.size(), f) ==
            samples.size(),
        "write PCM");
  check(fclose(f) == 0, "close PCM");
}
void varied(Path &p, const Samples &in, Samples &out) {
  const int chunks[] = {1, 7, 23, 24, 25, 64, 127, 256, 1024};
  size_t offset = 0, call = 0;
  while (offset < in.size()) {
    int count = std::min(size_t(chunks[call++ % 9]), in.size() - offset);
    p.Process(nullptr, nullptr, 0);
    p.Process(in.data() + offset, out.data() + offset, count);
    offset += count;
  }
}
void contracts(int rate, const char *directory) {
  int n = rate * 2;
  auto &a = result;
  auto &b = comparison;
  Phase phase(rate, "contract_fixture");
  input.resize(n);
  a.resize(n);
  b.resize(n);
  uint32_t rng = 234567;
  for (auto &f : input) {
    rng = rng * 1664525u + 1013904223u;
    f.l = (int32_t(rng) / 2147483648.0f) * 0.1f;
    rng = rng * 1664525u + 1013904223u;
    f.r = (int32_t(rng) / 2147483648.0f) * 0.1f;
  }
  phase.Next("contract_bypass");
  input[2011] = {-0.0f, 0.0f};
  init(path, rate);
  varied(path, input, a);
  for (int i = 0; i < n; ++i) {
    Stereo expected = i < 128 ? Stereo{} : input[i - 128];
    check(a[i].l == expected.l && a[i].r == expected.r,
          "bypass is exact delayed stereo");
  }
  check(std::memcmp(a.data() + 128, input.data(), (n - 128) * sizeof(Stereo)) ==
            0,
        "bypass preserves float bits including signed zero");
  check(path.missed() == 0 && path.high_water() < 256,
        "bounded bypass buffers");
  write(directory, "input", rate, input);
  write(directory, "bypass", rate, a);
  phase.Next("contract_identity");
  // Identity substitutes for the resonator only, exposing conversion phase.
  init(path, rate, 0, 1, false, true);
  path.SetMix(1, false);
  varied(path, input, a);
  init(reference, rate, 0, 1, false, true);
  reference.SetMix(1, false);
  b = input;
  reference.Process(b.data(), b.data(), n);
  check(std::memcmp(a.data(), b.data(), n * sizeof(Stereo)) == 0,
        "identity chunk and in-place invariance");
  write(directory, "identity", rate, a);
  std::fill(input.begin(), input.end(), Stereo{});
  phase.Next("contract_impulse");
  input[2048] = {1.0f, -0.5f};
  init(path, rate, 0, 1, false, true);
  path.SetMix(1, false);
  varied(path, input, a);
  write(directory, "impulse", rate, a);
  int peak = 0;
  for (int i = 0; i < n; ++i)
    if (std::abs(a[i].l) > std::abs(a[peak].l))
      peak = i;
  check(peak == 2048 + 128, "wet impulse latency 128 frames");
  for (int i = 0; i < n; ++i)
    input[i] = {float(0.2 * std::sin(2 * gr1_rings::kPi * 1000 * i / rate)),
                float(0.1 * std::cos(2 * gr1_rings::kPi * 731 * i / rate))};
  phase.Next("contract_half_mix");
  init(path, rate, 0, 1, false, true);
  path.SetMix(0.5, false);
  varied(path, input, a);
  write(directory, "half-mix", rate, a);
  write(directory, "tones", rate, input);
  phase.Next("contract_tail");
  // Feed the end of a take and drain transport with explicit silence. The
  // resonator can ring longer; this check concerns the adapter, not decay.
  std::fill(input.begin(), input.end(), Stereo{});
  input[n - 129] = {1, -.5f};
  init(path, rate, 0, 1, false, true);
  path.SetMix(1, false);
  varied(path, input, a);
  check(std::abs(a[n - 1].l) > .5f, "transport tail retained through silence");
  for (int i = 0; i < n; ++i)
    input[i] = {float(0.2 * std::sin(2 * gr1_rings::kPi * 1000 * i / rate)),
                float(0.1 * std::cos(2 * gr1_rings::kPi * 731 * i / rate))};
  init(path, rate);
  path.SetMix(1, false);
  phase.Next("contract_wet_reference");
  varied(path, input, a);
  write(directory, "wet-reference", rate, a);
  phase.Next("contract_toggle");
  // Exercise every mix endpoint, bypass entry/release and a rapid reversal.
  init(path, rate);
  path.SetMix(1, false);
  path.Process(input.data(), a.data(), rate / 2);
  path.SetMix(1, true);
  path.Process(input.data() + rate / 2, a.data() + rate / 2, rate / 2);
  for (int i = rate / 2 + int(std::ceil(.005 * rate)) + 2; i < rate; ++i)
    check(a[i].l == input[i - 128].l && a[i].r == input[i - 128].r,
          "bypass settles exactly");
  path.SetMix(1, false);
  path.Process(input.data() + rate, a.data() + rate, 1);
  path.SetMix(1, true);
  path.Process(input.data() + rate + 1, a.data() + rate + 1, 9);
  path.SetMix(1, false);
  path.Process(input.data() + rate + 10, a.data() + rate + 10, n - rate - 10);
  write(directory, "bypass-toggle", rate, a);
  check(path.missed() == 0, "no wet starvation through toggles");
  phase.Next("contract_single_stage_src");
  // Standalone SRC tones expose images and aliases independently of Rings.
  gr1_rings::Converter<2> converter;
  for (bool up : {true, false}) {
    int source_rate = up ? rate : 48000;
    int dest_rate = up ? 48000 : rate;
    double tone = up ? 18000 : 23000;
    converter.Init(source_rate, dest_rate, 32);
    a.resize(dest_rate * 2);
    size_t written = 0;
    for (int i = 0; i < source_rate * 2; ++i) {
      float pair[2] = {
          float(.2 * std::sin(2 * gr1_rings::kPi * tone * i / source_rate)), 0};
      converter.Push(pair, [&](const float *f) {
        if (written < a.size())
          a[written++] = {f[0], f[1]};
      });
    }
    check(written == a.size(), "single-stage exact frame count");
    write(directory, up ? "up-tone" : "down-tone", rate, a);
  }
  phase.Next("contract_long_clock");
  // Long rational-clock run, 10 seconds plus a partial DSP block.
  init(path, rate, 0, 1, false, true);
  path.SetMix(1, false);
  Stereo in[257] = {}, out[257];
  int total = rate * 10 + 13;
  for (int i = 0; i < total; i += 257)
    path.Process(in, out, std::min(257, total - i));
  uint64_t converted_frames = (uint64_t(total) * 48000 + rate - 1) / rate;
  check(path.blocks() == converted_frames / 24, "exact rational clock count");
  check(path.missed() == 0 && path.high_water() < 256,
        "long-run bounded queue");
  printf(
      "{\"check\":\"transport\",\"rate\":%d,\"latency_frames\":128,\"latency_"
      "ms\":%.6f,\"queue_high_water\":%d,\"missed\":%llu,\"long_frames\":%d}\n",
      rate, 128000.0 / rate, path.high_water(),
      (unsigned long long)path.missed(), total);
}
void render(int rate, int model, int voices, bool internal,
            const char *directory) {
  int n = rate * 4;
  auto &in = input;
  auto &out = result;
  auto &compare = comparison;
  in.resize(n);
  out.resize(n);
  compare.resize(n);
  uint32_t rng = 12345;
  for (int i = 0; i < n; ++i) {
    rng = rng * 1664525u + 1013904223u;
    int phase = i % (rate / 4);
    float x = phase < rate / 50 ? ((rng >> 8) / 8388608.0f - 1) * .2f *
                                      std::exp(-phase / (rate * .0025f))
                                : 0;
    in[i] = {x, x * .6f};
  }
  init(path, rate, model, voices, internal);
  path.SetMix(1, false);
  double times[751];
  int timing_count = 0;
  timespec start, end, cpu_start, cpu_end;
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_start);
  for (int offset = 0; offset < n; offset += 256) {
    clock_gettime(CLOCK_MONOTONIC, &start);
    path.Process(in.data() + offset, out.data() + offset,
                 std::min(256, n - offset));
    clock_gettime(CLOCK_MONOTONIC, &end);
    times[timing_count++] = seconds(end, start) * 1e6;
  }
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_end);
  init(reference, rate, model, voices, internal);
  reference.SetMix(1, false);
  varied(reference, in, compare);
  check(std::memcmp(out.data(), compare.data(), n * sizeof(Stereo)) == 0,
        "Rings chunk invariance");
  double energy = 0, peak = 0;
  for (auto f : out)
    for (float x : {f.l, f.r}) {
      check(std::isfinite(x), "finite wet sample");
      energy += double(x) * x;
      peak = std::max(peak, double(std::abs(x)));
    }
  check(energy > 1e-8, "non-silent wet render");
  check(path.missed() == 0 && path.high_water() < 256, "wet transport bounded");
  std::sort(times, times + timing_count);
  char name[64];
  snprintf(name, sizeof(name), "%s-%d-%d", internal ? "internal" : "external",
           model, voices);
  write(directory, name, rate, out);
  printf("{\"case\":\"%s\",\"rate\":%d,\"frames\":%d,\"rms\":%.9f,\"peak\":%."
         "9f,\"cpu_seconds\":%.6f,\"callback_p99_us\":%.3f,\"callback_max_us\":"
         "%.3f,\"missed\":%llu,\"queue_high_water\":%d}\n",
         name, rate, n, std::sqrt(energy / (n * 2)), peak,
         seconds(cpu_end, cpu_start), times[timing_count * 99 / 100],
         times[timing_count - 1], (unsigned long long)path.missed(),
         path.high_water());
  fflush(stdout);
}
#include "measure.inc"
void width_contract(int rate, const char *directory) {
  const int n = rate * 2;
  input.resize(n);
  result.resize(n);
  comparison.resize(n);
  uint32_t rng = 12345;
  for (int i = 0; i < n; ++i) {
    rng = rng * 1664525u + 1013904223u;
    const int phase = i % (rate / 2);
    float x = phase < 960
      ? ((rng >> 8) / 8388608.f - 1.f) * .2f * std::exp(-phase / 120.f) : 0.f;
    input[i] = {x, -.3f * x};
  }
  init(path, rate, 0, 4);
  path.SetMix(1, false);
  varied(path, input, result);
  write(directory, "width-wide", rate, result);
  init(reference, rate, 0, 4);
  reference.SetMix(1, false);
  reference.SetWidth(0);
  varied(reference, input, comparison);
  write(directory, "width-center", rate, comparison);
  for (int i = 1024; i < n; ++i) {
    const float mid = (result[i].l + result[i].r) * .5f;
    check(comparison[i].l == comparison[i].r &&
          std::abs(comparison[i].l - mid) < 1e-7f, "wet centered without changing original DSP");
  }
  init(reference, rate, 0, 4);
  reference.SetWidth(0);
  reference.SetMix(.5f, false);
  varied(reference, input, comparison);
  write(directory, "width-half", rate, comparison);
  write(directory, "width-input", rate, input);
}
int trigger_contracts() {
  rings::Patch patch = {.35f,.65f,.7f,.3f};
  input.resize(1024);result.resize(1024);comparison.resize(1024);
  init(path,44100,1,1);path.Configure(1,1,48,patch);path.SetTriggerMask(7);
  path.Trigger(3);path.Process(input.data(),result.data(),512);
  check(path.external_strums()==1,"simultaneous gate rises make one strum");
  path.Process(input.data(),result.data(),512);
  check(path.external_strums()==1,"held level cannot retrigger");
  path.Trigger(1);path.Trigger(2);path.Process(input.data(),result.data(),512);
  check(path.external_strums()==3,"distinct pending edges reach distinct Rings blocks");
  path.Trigger(2);path.SetTriggerMask(1);path.Process(input.data(),result.data(),512);
  check(path.external_strums()==3,"route removal filters pending source identity");
  path.Trigger(1);path.SetTriggerMask(0);path.Process(input.data(),result.data(),512);
  check(path.external_strums()==3,"disconnect clears pending event");
  check(path.trigger_overflow()==0,"bounded ordinary queue has no overflow");
  path.Reset();path.SetTriggerMask(7);path.Process(input.data(),result.data(),512);
  check(path.external_strums()==0,"restart clears pending events and counters");

  Params cfg = {1,0,1,4,.35f,48,.35f,.65f,.7f,.3f,0,
                {gr1_motion::Settings::Default(),{},7}};
  cfg.motion.settings.marbles_hz=10;cfg.motion.settings.jitter=1;
  for(auto& route:cfg.motion.routes) route={8,7,0};
  const int frames=44100;
  input.resize(frames);result.resize(frames);comparison.resize(frames);
  for(int i=0;i<frames;++i) input[i]={float(1500*std::sin(.071*i)),float(800*std::sin(.113*i))};
  uint32_t gates[2][2]={};float cvs[2][8], effective[2][7];
  const int partitions[]={1,7,23,25,64,511,256};
  for(int pass=0;pass<2;++pass) {
    stmlib::Random::Seed(0x12345678);
    auto* processor=static_cast<Processor*>(gr1_rings_create());
    check(processor!=nullptr,"trigger processor allocation");
    if(!processor) return 1;
    auto& out=pass?comparison:result;
    int done=0,call=0;
    while(done<frames) {
      const int n=std::min(frames-done,pass?partitions[call++%7]:256);
      check(gr1_rings_process(processor,&cfg,0,reinterpret_cast<float*>(input.data()),reinterpret_cast<float*>(out.data()))==1,"zero-frame callback accepted");
      check(gr1_rings_process(processor,&cfg,n,reinterpret_cast<float*>(input.data()+done),reinterpret_cast<float*>(out.data()+done))==1,"trigger callback accepted");
      done+=n;
    }
    gr1_rings_readback(processor,cvs[pass],effective[pass],gates[pass]);
    check(gates[pass][1]>0,"original Scatter gates produce strums");
    check(processor->path.trigger_overflow()==0,"original endpoint gates fit queue");
    gr1_rings_destroy(processor);
  }
  check(std::memcmp(result.data(),comparison.data(),frames*sizeof(Stereo))==0,"trigger PCM is callback-partition independent");
  check(std::memcmp(cvs[0],cvs[1],sizeof(cvs[0]))==0,"unmodified source CV is partition independent");
  check(std::memcmp(gates[0],gates[1],sizeof(gates[0]))==0,"gate state and real strums are partition independent");
  for(auto frame:result) check(std::isfinite(frame.l)&&std::isfinite(frame.r),"finite triggered PCM");

  // Verify the consumer PCM as well as the adapter's event counter.
  cfg.motion.trigger_mask=0;
  stmlib::Random::Seed(0x12345678);
  auto* unrouted=static_cast<Processor*>(gr1_rings_create());
  for(int done=0;done<frames;) {
    const int n=std::min(frames-done,256);
    gr1_rings_process(unrouted,&cfg,n,reinterpret_cast<float*>(input.data()+done),reinterpret_cast<float*>(comparison.data()+done));
    done+=n;
  }
  check(std::memcmp(result.data(),comparison.data(),frames*sizeof(Stereo))!=0,"external strums change original Rings PCM");
  gr1_rings_destroy(unrouted);

  auto* processor=static_cast<Processor*>(gr1_rings_create());
  cfg.motion.settings.enabled=2;cfg.motion.settings.marbles_hz=.01f;
  cfg.motion.settings.jitter=0;cfg.motion.trigger_mask=2;
  gr1_rings_process(processor,&cfg,512,reinterpret_cast<float*>(input.data()),reinterpret_cast<float*>(result.data()));
  check(processor->path.external_strums()==1,"initial high T2 is one genuine startup rise");
  processor->path.Trigger(2);
  cfg.enabled=0;
  gr1_rings_process(processor,&cfg,512,reinterpret_cast<float*>(input.data()),reinterpret_cast<float*>(result.data()));
  gr1_rings_process(processor,&cfg,0,reinterpret_cast<float*>(input.data()),reinterpret_cast<float*>(result.data()));
  uint32_t stopped[2];float cv[8],eff[7];gr1_rings_readback(processor,cv,eff,stopped);
  check(stopped[0]==0,"Off reports low gates");
  cfg.enabled=1;
  gr1_rings_process(processor,&cfg,512,reinterpret_cast<float*>(input.data()),reinterpret_cast<float*>(result.data()));
  check(processor->path.external_strums()==1,"re-enable starts fresh without stale pending event");
  gr1_rings_destroy(processor);
  std::printf("{\"trigger_contract_failures\":%d,\"partitioned_strums\":%u}\n",failures,gates[0][1]);
  return failures?1:0;
}
} // namespace
int main(int argc, char **argv) {
  if(argc==2 && std::strcmp(argv[1],"--triggers")==0) return trigger_contracts();
  if (argc > 1 && std::strcmp(argv[1], "--measure") == 0)
    return measure(argc, argv);
  const char *directory = nullptr;
  if (argc == 3 && std::strcmp(argv[1], "--output-dir") == 0)
    directory = argv[2];
  else if (argc != 1) {
    fprintf(stderr,
            "Usage: %s [--output-dir EMPTY_DIRECTORY] or --measure PHASE "
            "[--rate RATE --frames N --model N --voices N --internal]\n",
            argv[0]);
    return 2;
  }
  check(!path.Init(32000, 0, 1, false), "unsupported rate rejected");
  check(!path.Init(44100, 3, 1, false), "unsupported model rejected");
  check(!path.Init(44100, 0, 3, false), "unsupported polyphony rejected");
  for (int rate : {44100, 48000}) {
    contracts(rate, directory);
    width_contract(rate, directory);
    for (bool internal : {false, true})
      for (int model = 0; model < 3; ++model)
        for (int voices : {1, 2, 4})
          render(rate, model, voices, internal, directory);
  }
  printf("{\"failures\":%d,\"path_bytes\":%zu,\"audio_opened\":false}\n",
         failures, sizeof(Path));
  return failures ? 1 : 0;
}
