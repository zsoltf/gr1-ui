// Offline feasibility harness; the original Rings DSP is compiled separately.
// No audio device, vendor engine, panel interface or network is opened.
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <time.h>

#include "rings/dsp/part.h"
#include "stmlib/utils/random.h"

namespace {
constexpr int kRate = 48000;
constexpr int kBlock = 24;
constexpr int kFrames = kRate * 4;
constexpr int kBlocks = kFrames / kBlock;
constexpr int kCases = 18;
// Match upstream firmware's zero-initialized static storage.
rings::Part parts[kCases];
uint16_t reverb[kCases][32768];
double block_us[kBlocks];

double seconds(const timespec& end, const timespec& start) {
  return (end.tv_sec - start.tv_sec) + (end.tv_nsec - start.tv_nsec) * 1e-9;
}
void word(FILE* file, uint32_t value, int bytes) {
  for (int i = 0; i < bytes; ++i) fputc(value >> (8 * i) & 255, file);
}
FILE* open_wav(const char* directory, bool internal, int model, int voices) {
  char path[4096];
  int length = snprintf(path, sizeof(path), "%s/%s-%d-%d.wav", directory,
                        internal ? "source" : "excited", model, voices);
  if (length < 0 || length >= static_cast<int>(sizeof(path))) return nullptr;
  // Existing takes are never overwritten, including during a repeated probe.
  FILE* file = fopen(path, "wbx");
  if (!file) return nullptr;
  fwrite("RIFF", 1, 4, file);
  word(file, 36 + kFrames * 4, 4);
  fwrite("WAVEfmt ", 1, 8, file);
  word(file, 16, 4); word(file, 1, 2); word(file, 2, 2);
  word(file, kRate, 4); word(file, kRate * 4, 4);
  word(file, 4, 2); word(file, 16, 2);
  fwrite("data", 1, 4, file); word(file, kFrames * 4, 4);
  return file;
}
}  // namespace

int main(int argc, char** argv) {
  const char* directory = nullptr;
  if (argc == 3 && strcmp(argv[1], "--wav-dir") == 0) directory = argv[2];
  else if (argc != 1) {
    fprintf(stderr, "Usage: %s [--wav-dir EXISTING_DIRECTORY]\n", argv[0]);
    return 2;
  }
  printf("{\"rate\":%d,\"block_frames\":%d,\"audio_seconds_per_case\":4,"
         "\"cases\":%d,\"static_bytes\":%zu,\"writes_wav\":%s}\n",
         kRate, kBlock, kCases, sizeof(parts) + sizeof(reverb) + sizeof(block_us),
         directory ? "true" : "false");
  const int polyphony[] = {1, 2, 4};
  int test = 0;
  for (int source = 0; source < 2; ++source) {
    for (int model = 0; model < 3; ++model) {
      for (int voices : polyphony) {
        auto& part = parts[test];
        part.Init(reverb[test++]);
        part.set_model(static_cast<rings::ResonatorModel>(model));
        part.set_polyphony(voices);
        rings::Patch patch = {0.35f, 0.65f, 0.7f, 0.3f};
        rings::PerformanceState state = {};
        state.internal_exciter = source;
        stmlib::Random::Seed(0x12345678);
        FILE* wav = directory ? open_wav(directory, source, model, voices) : nullptr;
        if (directory && !wav) { perror("Open new WAV"); return 2; }
        double energy = 0.0, peak = 0.0, render_seconds = 0.0;
        uint32_t rng = 12345;
        timespec cpu_start, cpu_end;
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_start);
        for (int block = 0; block < kBlocks; ++block) {
          int offset = block * kBlock;
          float in[kBlock] = {}, out[kBlock], aux[kBlock];
          state.strum = offset % 24000 == 0;
          state.note = 48.0f + (offset / 24000 % 4) * 5.0f;
          for (int j = 0; j < kBlock; ++j) {
            rng = rng * 1664525u + 1013904223u;
            int phase = (offset + j) % 12000;
            if (!source && phase < 960)
              in[j] = ((rng >> 8) / 8388608.0f - 1.0f) *
                      0.2f * std::exp(-phase / 120.0f);
          }
          timespec start, end;
          clock_gettime(CLOCK_MONOTONIC, &start);
          part.Process(state, patch, in, out, aux, kBlock);
          clock_gettime(CLOCK_MONOTONIC, &end);
          double elapsed = seconds(end, start);
          render_seconds += elapsed;
          block_us[block] = elapsed * 1e6;
          for (int j = 0; j < kBlock; ++j) {
            for (float value : {out[j], aux[j]}) {
              if (!std::isfinite(value)) {
                fprintf(stderr, "Nonfinite sample in case %d frame %d\n", test, offset+j);
                return 3;
              }
              energy += double(value) * value;
              peak = std::max(peak, double(std::abs(value)));
              if (wav) {
                float limited = std::max(-1.0f, std::min(1.0f, value));
                word(wav, static_cast<uint16_t>(static_cast<int16_t>(
                              std::round(limited * 32767.0f))), 2);
              }
            }
          }
        }
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_end);
        if (wav) {
          bool failed = ferror(wav);
          failed = fclose(wav) != 0 || failed;
          if (failed) { fprintf(stderr, "WAV write failed\n"); return 2; }
        }
        std::sort(block_us, block_us + kBlocks);
        double rms = std::sqrt(energy / (kFrames * 2));
        printf("{\"source\":\"%s\",\"model\":%d,\"voices\":%d,"
               "\"frames\":%d,\"rms\":%.9f,\"peak\":%.9f,"
               "\"render_wall_seconds\":%.9f,\"case_cpu_seconds\":%.9f,"
               "\"block_p50_us\":%.3f,\"block_p99_us\":%.3f,\"block_max_us\":%.3f}\n",
               source ? "internal" : "external", model, voices, kFrames, rms, peak,
               render_seconds, seconds(cpu_end, cpu_start), block_us[kBlocks/2],
               block_us[kBlocks*99/100], block_us[kBlocks-1]);
        fflush(stdout);
        if (rms < 1e-6) { fprintf(stderr, "Silent case %d\n", test); return 4; }
      }
    }
  }
  return 0;
}
