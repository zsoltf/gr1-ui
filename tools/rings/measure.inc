// Included inside the path probe's namespace; reuses its PCM fixtures and
// reporting helpers. A single bounded phase per process, with no audio I/O.
// This is instrumentation for the real Path/Part, not another DSP adapter.
// File-scope zero storage avoids a local-static C++ guard runtime on Jessie.
rings::Part direct;
uint16_t direct_reverb[32768];

bool integer(const char *text, int &value) {
  char *end = nullptr;
  long n = std::strtol(text, &end, 10);
  if (!*text || *end || n < 1 || n > 48000)
    return false;
  value = int(n);
  return true;
}
int measure(int argc, char **argv) {
  const char *mode = argc > 2 ? argv[2] : "";
  if (std::strcmp(mode, "init") && std::strcmp(mode, "fixture") &&
      std::strcmp(mode, "convert") && std::strcmp(mode, "dsp") &&
      std::strcmp(mode, "path") && std::strcmp(mode, "insert") && std::strcmp(mode,"insert_motion")) {
    fprintf(stderr,
            "Measurement phase must be init, fixture, convert, dsp, path or insert\n");
    return 2;
  }
  int rate = 44100, frames = 0, model = 0, voices = 1;
  bool internal = false;
  for (int i = 3; i < argc; ++i) {
    if (!std::strcmp(argv[i], "--internal")) {
      internal = true;
      continue;
    }
    const char *option = argv[i];
    int value;
    if (++i == argc || !integer(argv[i], value)) {
      // Model 0 is the sole valid zero-valued numeric option.
      if (i == argc || std::strcmp(option, "--model") ||
          std::strcmp(argv[i], "0")) {
        fprintf(stderr, "Invalid or missing numeric measurement option\n");
        return 2;
      }
      value = 0;
    }
    if (!std::strcmp(option, "--rate"))
      rate = value;
    else if (!std::strcmp(option, "--frames"))
      frames = value;
    else if (!std::strcmp(option, "--model"))
      model = value;
    else if (!std::strcmp(option, "--voices"))
      voices = value;
    else {
      fprintf(stderr, "Unknown measurement option: %s\n", option);
      return 2;
    }
  }
  if (rate != 44100 && rate != 48000)
    return 2;
  if (!frames)
    frames = rate / 4;
  if (frames < 2048 || frames > rate / 4 || model > 2 ||
      (voices != 1 && voices != 2 && voices != 4))
    return 2;
  if (!std::strcmp(mode, "dsp") && rate != 48000)
    return 2;
  setvbuf(stdout, nullptr, _IOLBF, 0);
  printf("{\"event\":\"measurement_start\",\"phase\":\"%s\",\"rate\":%d,"
         "\"frames\":%d,\"model\":%d,\"voices\":%d,\"internal\":%s}\n",
         mode, rate, frames, model, voices, internal ? "true" : "false");
  fflush(stdout);
  Phase phase(rate, !std::strcmp(mode, "fixture") ? "fixture" : "init");
  // The direct DSP object has upstream's required static-zero storage.
  bool fixture = !std::strcmp(mode, "fixture");
  bool dsp = !std::strcmp(mode, "dsp");
  bool with_motion=!std::strcmp(mode,"insert_motion");
  bool insert = !std::strcmp(mode, "insert") || with_motion;
  if (insert && (rate != 44100 || internal))
    return 2;
  void *processor = nullptr;
  Params cfg = {1, 0, uint32_t(model), uint32_t(voices),
                .35f, 48.f, .35f, .65f, .7f, .3f, 0.f};
  if(with_motion) {
    cfg.motion.settings=gr1_motion::Settings::Default();
    cfg.motion.settings.tides_hz=3;cfg.motion.settings.marbles_hz=10;
    for(int i=0;i<8;++i) cfg.motion.routes[i]={uint32_t(i),uint32_t(i%7),i==0?12.f:25.f};
  }
  if (fixture) {
    // Reproduce the original harness's maximum 4.6 MB fixture footprint,
    // independently of conversion, Part initialization and processing.
    input.resize(192000);
    result.resize(192000);
    comparison.resize(192000);
    for (int i = 0; i < 192000; ++i)
      input[i] = {float(i % 997) / 9970.0f, -float(i % 991) / 9910.0f};
    result = input;
    comparison = result;
    double sum = 0;
    for (auto f : comparison)
      sum += f.l - f.r;
    phase.Finish();
    printf("{\"event\":\"measurement_end\",\"phase\":\"fixture\",\"fixture_"
           "bytes\":%zu,\"checksum\":%.9f,\"failures\":0}\n",
           sizeof(input.frames) * 3, sum);
    return 0;
  }
  stmlib::Random::Seed(0x12345678);
  if (insert) {
    processor = gr1_rings_create();
    if (!processor) return 1;
  } else if (dsp) {
    direct.Init(direct_reverb);
    direct.set_model(static_cast<rings::ResonatorModel>(model));
    direct.set_polyphony(voices);
  } else {
    check(
        path.Init(rate, model, voices, internal, !std::strcmp(mode, "convert")),
        "measurement init");
    path.SetMix(1, false);
  }
  phase.Finish();
  if (!std::strcmp(mode, "init")) {
    printf(
        "{\"event\":\"measurement_end\",\"phase\":\"init\",\"failures\":%d}\n",
        failures);
    return failures ? 1 : 0;
  }
  phase.Next("fixture");
  input.resize(frames);
  result.resize(frames);
  uint32_t rng = 12345;
  for (int i = 0; i < frames; ++i) {
    rng = rng * 1664525u + 1013904223u;
    float x =
        i < 960 ? ((rng >> 8) / 8388608.0f - 1.0f) * .2f * std::exp(-i / 120.0f)
                : 0;
    input[i] = {x, .6f * x};
    if (insert) {
      input[i].l *= 32768.f;
      input[i].r *= 32768.f;
    }
  }
  phase.Next(mode);
  double cpu_seconds = 0, max_us = 0, energy = 0, peak = 0;
  int last_progress = 0, callbacks = 0;
  for (int offset = 0; offset < frames;) {
    int count = std::min(dsp ? 24 : 256, frames - offset);
    float mono[24], out[24], aux[24];
    rings::Patch patch = {.35f, .65f, .7f, .3f};
    rings::PerformanceState state = {};
    state.internal_exciter = internal;
    state.note = 48;
    state.strum = offset == 0;
    if (dsp)
      for (int i = 0; i < count; ++i)
        mono[i] = (input[offset + i].l + input[offset + i].r) * .5f;
    timespec cpu_start, cpu_end, wall_start, wall_end;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_start);
    clock_gettime(CLOCK_MONOTONIC, &wall_start);
    if (insert) {
      check(gr1_rings_process(processor, &cfg, count,
            reinterpret_cast<const float *>(input.data() + offset),
            reinterpret_cast<float *>(result.data() + offset)) == 1,
            "insert processor accepted block");
    } else if (dsp)
      direct.Process(state, patch, mono, out, aux, count);
    else
      path.Process(input.data() + offset, result.data() + offset, count);
    clock_gettime(CLOCK_MONOTONIC, &wall_end);
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_end);
    cpu_seconds += seconds(cpu_end, cpu_start);
    max_us = std::max(max_us, seconds(wall_end, wall_start) * 1e6);
    ++callbacks;
    if (dsp)
      for (int i = 0; i < count; ++i)
        result[offset + i] = {out[i], aux[i]};
    if (insert)
      for (int i = 0; i < count; ++i) {
        result[offset + i].l /= 32768.f;
        result[offset + i].r /= 32768.f;
      }
    for (int i = 0; i < count; ++i)
      for (float x : {result[offset + i].l, result[offset + i].r}) {
        check(std::isfinite(x), "finite measurement output");
        energy += double(x) * x;
        peak = std::max(peak, double(std::abs(x)));
      }
    offset += count;
    if (offset - last_progress >= 1024 || offset == frames) {
      printf("{\"event\":\"progress\",\"phase\":\"%s\",\"processed_frames\":%d,"
             "\"process_cpu_seconds\":%.9f}\n",
             mode, offset, cpu_seconds);
      fflush(stdout);
      last_progress = offset;
    }
  }
  phase.Finish();
  check(energy > 1e-12, "nonzero measurement output");
  const gr1_rings::Path &transport = insert ? static_cast<Processor *>(processor)->path : path;
  if (!dsp)
    check(transport.missed() == 0 && transport.high_water() < 256,
          "measurement transport");
  printf("{\"event\":\"measurement_end\",\"phase\":\"%s\",\"rate\":%d,"
         "\"frames\":%d,\"audio_seconds\":%.9f,\"callbacks\":%d,\"process_cpu_"
         "seconds\":%.9f,\"callback_max_us\":%.3f,\"rms\":%.9f,\"peak\":%.9f,"
         "\"missed\":%llu,\"failures\":%d}\n",
         mode, rate, frames, double(frames) / rate, callbacks, cpu_seconds,
         max_us, std::sqrt(energy / (frames * 2)), peak,
         (unsigned long long)(dsp ? 0 : transport.missed()), failures);
  gr1_rings_destroy(processor);
  return failures ? 1 : 0;
}
