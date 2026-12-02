// Original public DSP only. Offline correctness and bounded CPU measurement.
#include "motion.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <new>
#include <time.h>

namespace {
gr1_motion::Sources source, other;
float samples[48000 * 12][8];
int failures = 0;
void check(bool yes, const char* text) {
  if (!yes) { ++failures; std::fprintf(stderr, "FAIL: %s\n", text); }
}
void init(gr1_motion::Sources& s, int rate) {
  s.~Sources();
  std::memset(static_cast<void*>(&s), 0, sizeof(s));
  new (&s) gr1_motion::Sources;
  s.Init(rate);
}
double elapsed(timespec a, timespec b) {
  return a.tv_sec - b.tv_sec + (a.tv_nsec - b.tv_nsec) * 1e-9;
}
int measure(int rate) {
  std::printf("{\"event\":\"measurement_start\",\"phase\":\"motion\",\"rate\":%d,\"model\":0,\"voices\":1,\"internal\":false}\n",rate);
  std::fflush(stdout);
  init(source, rate);
  auto cfg = gr1_motion::Settings::Default();
  cfg.tides_hz = 3;
  cfg.marbles_hz = 10;
  source.Configure(cfg);
  float cv[8];
  double sum = 0, peak = 0, max_us = 0;
  timespec start, finish;
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &start);
  const int frames = rate / 4;
  for (int done = 0; done < frames;) {
    const int n = std::min(256, frames - done);
    timespec before, after;
    clock_gettime(CLOCK_MONOTONIC, &before);
    source.Configure(cfg);
    for (int i = 0; i < n; ++i) {
      source.Next(cv);
      for (float value:cv) {
        if (!std::isfinite(value)) { check(false,"finite measured CV"); return 1; }
        sum += value * value; peak = std::max(peak,double(std::abs(value)));
      }
    }
    clock_gettime(CLOCK_MONOTONIC, &after);
    max_us = std::max(max_us,elapsed(after,before)*1e6);
    done += n;
  }
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &finish);
  std::printf("{\"event\":\"measurement_end\",\"phase\":\"motion\",\"rate\":%d,\"frames\":%d,\"audio_seconds\":0.25,\"process_cpu_seconds\":%.9f,\"callback_max_us\":%.3f,\"rms\":%.9f,\"peak\":%.9f,\"failures\":0}\n",
      rate,frames,elapsed(finish,start),max_us,std::sqrt(sum/(frames*8)),peak);
  return 0;
}
// Compare the adapter with an independent, unmodified upstream generator.
// Tides' looping output is volts (-5..+5), while host routes use -1..+1.
void tides_range_contract(int rate) {
  for (float smooth : {0.f, .5f, 1.f}) {
    init(source, rate);
    tides::PolySlopeGenerator reference;
    std::memset(static_cast<void*>(&reference), 0, sizeof(reference));
    reference.Init();
    auto cfg = gr1_motion::Settings::Default();
    cfg.enabled = 1;
    cfg.tides_hz = 3;
    cfg.smoothness = smooth;
    source.Configure(cfg);
    stmlib::GateFlags flags[gr1_motion::kBlock] = {};
    tides::PolySlopeGenerator::OutputSample block[gr1_motion::kBlock];
    float cv[8];
    int mismatches = 0, rail_samples = 0;
    float max_error = 0;
    for (int done = 0; done < rate * 2; done += gr1_motion::kBlock) {
      reference.Render(tides::RAMP_MODE_LOOPING, tides::OUTPUT_MODE_SLOPE_PHASE,
          tides::RANGE_CONTROL, cfg.tides_hz / rate, cfg.slope, cfg.shape,
          cfg.smoothness, cfg.shift, flags, nullptr, block, gr1_motion::kBlock);
      for (size_t n = 0; n < gr1_motion::kBlock; ++n) {
        source.Next(cv);
        for (size_t lane = 0; lane < 4; ++lane) {
          const float expected = gr1_motion::clamp(block[n].channel[lane] * .2f, -1, 1);
          const float error = std::abs(cv[lane] - expected);
          max_error = std::max(max_error, error);
          mismatches += error > 1e-6f;
          rail_samples += std::abs(cv[lane]) >= .999999f;
        }
      }
    }
    std::printf("{\"event\":\"tides_range\",\"rate\":%d,\"smoothness\":%.1f,\"mismatches\":%d,\"max_error\":%.9f,\"rail_samples\":%d}\n",
        rate, smooth, mismatches, max_error, rail_samples);
    check(mismatches == 0, "Drift retains original Tides waveform scaled from volts");
  }
}
// Independently drive the pinned Marbles generators with the host's chosen
// internal clocks/ranges, then compare every CV sample and firmware gate lane.
void marbles_range_contract(int rate) {
  for (float edge : {0.f, .5f, 1.f}) {
    init(source, rate);
    auto cfg = gr1_motion::Settings::Default();
    cfg.enabled = 2;
    cfg.seed += 1;
    cfg.marbles_hz = 4;
    cfg.bias = edge; cfg.spread = 1.f; cfg.steps = edge;
    cfg.jitter = 0; cfg.deja_vu = edge; cfg.length = edge == 0 ? 1 : 16;
    source.Configure(cfg);
    struct Reference {
      marbles::RandomGenerator random;
      marbles::RandomStream stream;
      marbles::TGenerator t;
      marbles::XYGenerator xy;
    } ref;
    std::memset(static_cast<void*>(&ref), 0, sizeof(ref));
    ref.random.Init(cfg.seed); ref.stream.Init(&ref.random);
    ref.t.Init(&ref.stream, rate); ref.xy.Init(&ref.stream, rate);
    marbles::Scale scale; scale.InitMajor();
    for (size_t ch = 0; ch < 4; ++ch) ref.xy.LoadScale(ch, 0, scale);
    ref.t.set_model(marbles::T_GENERATOR_MODEL_COMPLEMENTARY_BERNOULLI);
    ref.t.set_range(marbles::T_GENERATOR_RANGE_1X);
    ref.t.set_rate(12.f * std::log2(cfg.marbles_hz / 2.f));
    ref.t.set_bias(cfg.bias); ref.t.set_jitter(cfg.jitter);
    ref.t.set_deja_vu(cfg.deja_vu); ref.t.set_length(cfg.length);
    ref.t.set_pulse_width_mean(.42f); ref.t.set_pulse_width_std(0);
    marbles::GroupSettings x = {};
    x.control_mode = marbles::CONTROL_MODE_IDENTICAL;
    x.voltage_range = marbles::VOLTAGE_RANGE_FULL;
    x.spread = cfg.spread; x.bias = cfg.bias; x.steps = cfg.steps;
    x.deja_vu = cfg.deja_vu; x.length = cfg.length; x.ratio = {1, 1};
    auto y = x; y.ratio = {1, 2};
    stmlib::GateFlags flags[gr1_motion::kBlock] = {};
    float external[gr1_motion::kBlock] = {}, master[gr1_motion::kBlock] = {};
    float a[gr1_motion::kBlock] = {}, b[gr1_motion::kBlock] = {};
    bool gates[gr1_motion::kBlock * 2] = {};
    float block[gr1_motion::kBlock * 4], cv[8];
    marbles::Ramps ramps = {external, master, {a, b}};
    int cv_mismatches = 0, gate_mismatches = 0, rises = 0;
    bool previous = false;
    for (int done = 0; done < rate * 2; done += gr1_motion::kBlock) {
      ref.t.Process(false, flags, ramps, gates, gr1_motion::kBlock);
      ref.xy.Process(marbles::CLOCK_SOURCE_INTERNAL_T1_T2_T3, x, y, flags,
          ramps, block, gr1_motion::kBlock);
      for (size_t n = 0; n < gr1_motion::kBlock; ++n) {
        source.Next(cv);
        for (size_t lane = 0; lane < 4; ++lane) {
          const float expected = gr1_motion::clamp(block[n * 4 + lane] / 5.f, -1, 1);
          cv_mismatches += std::abs(cv[lane + 4] - expected) > 1e-6f;
        }
        // marbles.cc: ProcessBuffer maps gates[2*i], master<.5, gates[2*i+1].
        const uint32_t expected_gates = uint32_t(gates[n * 2])
            | (uint32_t(master[n] < .5f) << 1) | (uint32_t(gates[n * 2 + 1]) << 2);
        gate_mismatches += source.gates() != expected_gates;
        const bool high = source.gates() & 2;
        rises += high && !previous; previous = high;
      }
    }
    std::printf("{\"event\":\"marbles_range\",\"rate\":%d,\"edge\":%.1f,\"cv_mismatches\":%d,\"gate_mismatches\":%d,\"t2_rises\":%d}\n",
        rate, edge, cv_mismatches, gate_mismatches, rises);
    check(cv_mismatches == 0, "Scatter CV matches original Marbles volts / 5");
    check(gate_mismatches == 0, "Scatter T1/T2/T3 match firmware gate lanes");
    check(rises >= 7 && rises <= 9, "Scatter four-Hz master timing over two seconds");
  }
}
void contracts(int rate, const char* file) {
  init(source,rate);
  auto cfg=gr1_motion::Settings::Default();
  cfg.tides_hz = 1;
  cfg.marbles_hz = 4;
  source.Configure(cfg);
  float low[8], high[8], cv[8];
  std::fill(low,low+8,1); std::fill(high,high+8,-1);
  const int count=rate*12;
  for (int i=0;i<count;++i) {
    source.Next(samples[i]);
    for (size_t ch=0;ch<8;++ch) {
      const float v=samples[i][ch];
      if (!std::isfinite(v) || v < -1 || v > 1) { check(false,"finite bounded outputs"); return; }
      if (i>rate) { low[ch]=std::min(low[ch],v); high[ch]=std::max(high[ch],v); }
    }
  }
  int crossings=0;
  // Tides slope/phase output uses the original bipolar waveform.
  for (int i=rate+1;i<count;++i)
    if (samples[i-1][0]<0 && samples[i][0]>=0) ++crossings;
  check(crossings>=10 && crossings<=12,"Tides one-Hz timing over eleven seconds");
  for (size_t ch=0;ch<8;++ch) check(high[ch]-low[ch]>.05f,"all eight outputs move");
  init(other,rate);
  int done=0, block=0;
  const int partitions[]={1,23,24,255,256,511,7};
  while(done<count) {
    const int n=std::min(partitions[block++%7],count-done);
    other.Configure(cfg);
    for(int i=0;i<n;++i) {
      other.Next(cv);
      if(std::memcmp(cv,samples[done+i],sizeof(cv))) { check(false,"seeded partition independence"); return; }
    }
    done+=n;
  }
  cfg.seed+=1;
  init(other,rate); other.Configure(cfg);
  bool changed=false;
  for(int i=0;i<rate*3;++i) {
    other.Next(cv);
    changed |= std::memcmp(cv+4,samples[i]+4,4*sizeof(float))!=0;
  }
  check(changed,"different Marbles seed changes sequence");
  if(file) {
    FILE* f=std::fopen(file,"wb");
    check(f!=nullptr,"open CV output");
    if(f) { check(std::fwrite(samples,sizeof(samples[0]),count,f)==size_t(count),"write CV output"); std::fclose(f); }
  }
  std::printf("{\"rate\":%d,\"seconds\":12,\"tides_crossings\":%d,\"sources_bytes\":%zu,\"min\":[",rate,crossings,sizeof(source));
  for(int ch=0;ch<8;++ch) std::printf("%s%.6f",ch?",":"",low[ch]);
  std::printf("],\"max\":[");
  for(int ch=0;ch<8;++ch) std::printf("%s%.6f",ch?",":"",high[ch]);
  std::printf("]}\n");
  for (float edge : {0.f, .5f, 1.f}) {
    init(source,rate);
    cfg=gr1_motion::Settings::Default();
    cfg.tides_hz=10; cfg.marbles_hz=10;
    cfg.slope=edge;cfg.shape=edge;cfg.smoothness=edge;cfg.shift=edge;
    cfg.bias=edge;cfg.spread=edge;cfg.steps=edge;cfg.deja_vu=edge;
    cfg.jitter=edge;cfg.length=edge==0?1:16;
    source.Configure(cfg);
    for(int i=0;i<rate*2;++i) {
      source.Next(cv);
      for(float v:cv) if(!std::isfinite(v)||std::abs(v)>1) {check(false,"finite source endpoints");return;}
    }
    cfg.enabled=0; source.Configure(cfg);source.Next(cv);
    for(float v:cv) check(v==0,"disabled sources are zero");
  }
}
}
int main(int argc,char** argv) {
  marbles::LagProcessor lag;
  lag.Init();
  check(lag.Process(.75f,1.f,1.f)==.75f,"Marbles exact phase endpoint is defined");
  if(argc>2 && !std::strcmp(argv[1],"--measure")) {
    int rate=44100;
    for(int i=3;i+1<argc;++i) if(!std::strcmp(argv[i],"--rate")) rate=std::atoi(argv[++i]);
    if(std::strcmp(argv[2],"motion") || (rate!=44100 && rate!=48000)) return 2;
    return measure(rate);
  }
  marbles_range_contract(44100);
  marbles_range_contract(48000);
  tides_range_contract(44100);
  tides_range_contract(48000);
  contracts(44100,argc>1?argv[1]:nullptr);
  contracts(48000,argc>2?argv[2]:nullptr);
  std::printf("{\"failures\":%d,\"audio_opened\":false}\n",failures);
  return failures?1:0;
}
