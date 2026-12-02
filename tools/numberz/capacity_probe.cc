// Public-only capacity research: no native engine, audio device or installation.
#include "processor.h"
#include "programs.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <vector>
#include <sys/resource.h>
#include <time.h>

namespace {
constexpr unsigned kBlock = 128, kWarm = 4096, kFrames = 32768;
float defaults[gr1_numberz::kProgramCount][3];
using Node = std::unique_ptr<gr1_numberz::Processor>;
double seconds(timespec a, timespec b) {
  return a.tv_sec - b.tv_sec + (a.tv_nsec - b.tv_nsec) * 1e-9;
}
uint64_t rss_peak() {
  rusage r{}; getrusage(RUSAGE_SELF, &r);
#ifdef __APPLE__
  return r.ru_maxrss;
#else
  return uint64_t(r.ru_maxrss) * 1024;
#endif
}
struct Result { double cpu, p99, maximum, peak; };
bool measure(unsigned program, unsigned count, bool serial, bool report, Result& result,
             unsigned frames = kFrames) {
  std::vector<Node> nodes;
  for (unsigned i = 0; i < count; ++i) {
    Node p(new gr1_numberz::Processor);
    if (!p->Init() || !p->Load(gr1_numberz::kPrograms[program], 512) ||
        !p->Pots(defaults[program][0], defaults[program][1], defaults[program][2])) return false;
    nodes.push_back(std::move(p));
  }
  std::vector<float> input((kWarm + frames) * 2);
  for (unsigned n = 0; n < kWarm + frames; ++n) {
    const float burst = (n % 11025 < 512) ? .08f * std::exp(-float(n % 11025) / 80.f) : 0.f;
    input[n * 2] = .06f * std::sin(.071f * n) + burst;
    input[n * 2 + 1] = .05f * std::cos(.113f * n) - burst;
  }
  float output[kBlock * 2], wet[kBlock * 2];
  std::vector<double> costs(frames / kBlock);
  double peak = 0, sum = 0;
  for (unsigned frame = 0; frame < kWarm + frames; frame += kBlock) {
    const float* in = input.data() + frame * 2;
    timespec begin, end;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &begin);
    if (serial || count == 0) std::copy(in, in + kBlock * 2, output);
    else std::fill(output, output + kBlock * 2, 0.f);
    for (auto& node : nodes) {
      if (!node->Process(serial ? output : in, wet, kBlock)) return false;
      if (serial) std::copy(wet, wet + kBlock * 2, output);
      else for (unsigned i = 0; i < kBlock * 2; ++i) output[i] += wet[i] / float(count);
    }
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &end);
    if (frame >= kWarm) {
      const double us = seconds(end, begin) * 1e6;
      costs[(frame - kWarm) / kBlock] = us; sum += us;
      for (float value : output) {
        if (!std::isfinite(value)) return false;
        peak = std::max(peak, double(std::abs(value)));
      }
      if (!count && std::memcmp(in, output, sizeof(output))) return false;
    }
  }
  std::sort(costs.begin(), costs.end());
  result = {sum / (frames / 44100.) / 10000., costs[size_t((costs.size() - 1) * .99)], costs.back(), peak};
  if (report) std::printf("{\"program\":%u,\"instances\":%u,\"topology\":\"%s\","
    "\"frames\":%u,\"cpu_one_core_percent\":%.6f,\"callback_p99_us\":%.6f,"
    "\"callback_max_us\":%.6f,\"peak\":%.9f,\"processor_storage_bytes\":%zu,"
    "\"rss_peak_bytes\":%llu}\n", program, count, serial ? "serial" : "parallel",
    frames, result.cpu, result.p99, result.maximum, result.peak,
    sizeof(gr1_numberz::Processor) * count, static_cast<unsigned long long>(rss_peak()));
  std::fflush(stdout);
  return true;
}
}
int main(int argc, char** argv) {
  if (argc < 2) { std::fprintf(stderr, "Usage: capacity-probe PROGRAM_RECORDS [INSTANCE_COUNT ...]\n"); return 2; }
  FILE* records = std::fopen(argv[1], "rb");
  if (!records) return 2;
  for (unsigned p = 0; p < gr1_numberz::kProgramCount; ++p) {
    uint8_t image[512];
    if (std::fread(image, 1, 512, records) != 512 ||
        std::memcmp(image, gr1_numberz::kPrograms[p], 512) ||
        std::fread(defaults[p], sizeof(float), 3, records) != 3) return 3;
    for (float pot : defaults[p]) if (!std::isfinite(pot) || pot < 0 || pot > 1) return 3;
  }
  if (std::fgetc(records) != EOF) return 3;
  std::fclose(records);
  if (argc == 5 && !std::strcmp(argv[2], "--profile")) {
    const unsigned program = std::strtoul(argv[3], nullptr, 10);
    const unsigned count = std::strtoul(argv[4], nullptr, 10);
    if (program >= gr1_numberz::kProgramCount || !count) return 2;
    Result r;
    return measure(program, count, false, true, r, 128 * 10336) ? 0 : 4;
  }
  unsigned worst = 0; double worst_cost = 0;
  for (unsigned program = 0; program < gr1_numberz::kProgramCount; ++program) {
    Result r;
    if (!measure(program, 1, false, true, r)) return 4;
    if (r.cpu > worst_cost) { worst_cost = r.cpu; worst = program; }
  }
  Result dry;
  if (!measure(worst, 0, false, true, dry)) return 4;
  for (int arg = 2; arg < argc; ++arg) {
    char* end; const auto count = std::strtoul(argv[arg], &end, 10);
    if (*end || !count || count > UINT32_MAX) return 2;
    for (bool serial : {false, true}) {
      Result r;
      if (!measure(worst, count, serial, true, r)) return 4;
    }
  }
  std::printf("{\"programs\":%u,\"selected_heaviest_program\":%u,\"sample_rate\":44100,"
    "\"block_frames\":128,\"block_budget_us\":%.6f,\"audio_opened\":false}\n",
    gr1_numberz::kProgramCount, worst, 128. / 44100. * 1e6);
}
