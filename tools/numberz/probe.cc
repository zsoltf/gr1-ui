// Silent public-core memory/arithmetic probe; never opens audio or an engine.
#include "processor.h"
#include "programs.h"
#include <cstdio>
#include <memory>
#include <array>
#include <atomic>
#include <thread>
int main() {
  // Concurrent first creation exercises publication of the shared immutable
  // coefficient tables. Every processor retains independent audio history.
  std::array<std::array<float, 256>, 8> output{};
  std::array<std::thread, 8> threads;
  std::atomic<unsigned> ready{0}; std::atomic<bool> start{false}, ok{true};
  for (unsigned n = 0; n < threads.size(); ++n) threads[n] = std::thread([&, n] {
    ++ready; while (!start.load()) std::this_thread::yield();
    auto p = std::make_unique<gr1_numberz::Processor>();
    if (!p->Init() || !p->Load(gr1_numberz::kPrograms[0], 512) || !p->Pots(.5f, .5f, .5f)) { ok = false; return; }
    float input[256]; for (unsigned i = 0; i < 256; ++i) input[i] = .1f * std::sin(float(i) * .071f);
    for (unsigned block = 0; block < 8; ++block)
      if (!p->Process(input, output[n].data(), 128)) { ok = false; return; }
  });
  while (ready.load() != threads.size()) std::this_thread::yield();
  start = true; for (auto& thread : threads) thread.join();
  if (!ok.load()) return 6;
  for (unsigned n = 1; n < output.size(); ++n) if (output[n] != output[0]) return 7;
  std::puts("PASS eight concurrent first initializations, identical independent audio histories");
  auto processor = std::make_unique<gr1_numberz::Processor>();
  if (!processor->Init()) return 1;
  float input[256], samples[256];
  for (unsigned program = 0; program < gr1_numberz::kProgramCount; ++program) {
    if (!processor->Load(gr1_numberz::kPrograms[program], 512)) return 2;
    for (unsigned block = 0; block < 512; ++block) {
      const float value = block < 128 ? 0.f : block < 384 ? .5f : 1.f;
      if (!processor->Pots(value, value, value)) return 3;
      for (unsigned n = 0; n < 128; ++n) {
        input[n * 2] = .1f * std::sin((block * 128 + n) * .071f);
        input[n * 2 + 1] = -.07f * std::cos((block * 128 + n) * .113f);
      }
      if (!processor->Process(input, samples, 128)) return 4;
      for (float v : samples) if (!std::isfinite(v)) return 5;
    }
    std::printf("program%u finite through65536 host frames/endpoints\n", program);
  }
  std::puts("PASS public NumberZ library sanitizer probe");
}
