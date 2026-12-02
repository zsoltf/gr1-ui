// Compare converter layout changes with an independently preserved header.
// Compile with GR1_CONVERTER_REFERENCE naming the pre-change converter.h.
#include <algorithm>
#include <array>
#include <bit>
#include <cfenv>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>

#ifndef GR1_CONVERTER_REFERENCE
#error "Define GR1_CONVERTER_REFERENCE as the preserved converter header path"
#endif
// Test-only access compares the semantic histories and clocks without adding
// diagnostic methods or state to the production converter.
#define private public
#define gr1_dsp reference_dsp
#include GR1_CONVERTER_REFERENCE
#undef gr1_dsp
#undef GR1_DSP_CONVERTER_H_
#include "converter.h"
#undef private
#pragma STDC FENV_ACCESS ON

static void SetFlush(bool enabled) {
#if defined(__aarch64__)
  uint64_t control;
  asm volatile("mrs %0, fpcr" : "=r"(control));
  control = (control & ~(1ull << 24)) | (uint64_t(enabled) << 24);
  asm volatile("msr fpcr, %0" :: "r"(control) : "memory");
#elif defined(__arm__)
  uint32_t control;
  asm volatile("vmrs %0, fpscr" : "=r"(control));
  control = (control & ~(1u << 24)) | (uint32_t(enabled) << 24);
  asm volatile("vmsr fpscr, %0" :: "r"(control) : "memory");
#else
  if (enabled) std::abort();
#endif
  volatile float tiny = std::bit_cast<float>(uint32_t(1)), scale = 2.f;
  const float result = tiny * scale;
  if (std::bit_cast<uint32_t>(result) != (enabled ? 0u : 2u)) std::abort();
}

template<class Reference, class Candidate>
static void EqualState(const Reference& reference, const Candidate& candidate) {
  if (reference.input_count_ != candidate.input_count_ ||
      reference.output_count_ != candidate.output_count_ ||
      reference.next_whole_ != candidate.next_whole_ ||
      reference.remainder_ != candidate.remainder_ ||
      reference.phase_ != candidate.phase_) std::abort();
  for (unsigned slot = 0; slot < 256; ++slot)
    for (unsigned channel = 0; channel < 2; ++channel)
      if (std::bit_cast<uint32_t>(reference.history_[slot][channel]) !=
          std::bit_cast<uint32_t>(candidate.history_[channel][slot])) std::abort();
}

template<int MaxPhases, bool Shared>
static void Compare(int input_rate, int output_rate, double delay) {
  auto reference = std::make_unique<reference_dsp::Converter<2, MaxPhases, Shared>>();
  auto candidate = std::make_unique<gr1_dsp::Converter<2, MaxPhases, Shared>>();
  std::fesetround(FE_TONEAREST);
  SetFlush(false);
  if (!reference->Init(input_rate, output_rate, delay) ||
      !candidate->Init(input_rate, output_rate, delay)) std::abort();
  EqualState(*reference, *candidate);
  const auto& old_table = reference->coefficients_.table();
  const auto& new_table = candidate->coefficients_.table();
  for (int phase = 0; phase < reference->phases_; ++phase) {
    if (old_table.first_offset[phase] != new_table.first_offset[phase] ||
        std::memcmp(old_table.weights[phase], new_table.weights[phase],
                    sizeof(old_table.weights[phase]))) std::abort();
  }
  for (bool flush : {false, true}) {
#if !defined(__aarch64__) && !defined(__arm__)
    if (flush) continue;
#endif
    for (int mode : {FE_TONEAREST, FE_UPWARD, FE_DOWNWARD, FE_TOWARDZERO}) {
      reference->Reset();
      candidate->Reset();
      EqualState(*reference, *candidate);
      std::fesetround(mode);
      SetFlush(flush);
      uint32_t random = 871;
      uint64_t outputs = 0;
      for (unsigned frame_index = 0; frame_index < 20000; ++frame_index) {
        if (frame_index == 137 || frame_index == 8193) {
          reference->Reset();
          candidate->Reset();
          EqualState(*reference, *candidate);
        }
        float input[2];
        for (float& sample : input) {
          random = random * 1664525u + 1013904223u;
          uint32_t bits = random;
          // Ordinary audio, signed subnormals, extreme finite values, zeros,
          // infinities and NaN payloads cross startup, wraps and phase cycles.
          switch ((frame_index / 257) % 5) {
            case 0: bits = (bits & 0x807fffff) | 0x3d000000; break;
            case 1: bits &= 0x807fffff; break;
            case 2: bits = (bits & 0x807fffff) | 0x7f000000; break;
            case 3: bits = (bits & 0x80000000) | (frame_index % 3 ? 0 : 0x7f800000); break;
          }
          sample = std::bit_cast<float>(bits);
        }
        std::array<float, 8> before{}, after{};
        unsigned old_count = 0, new_count = 0;
        std::feclearexcept(FE_ALL_EXCEPT);
        reference->Push(input, [&](const float* pair) {
          if (old_count + 2 > before.size()) std::abort();
          before[old_count++] = pair[0];
          before[old_count++] = pair[1];
        });
        const int old_flags = std::fetestexcept(FE_ALL_EXCEPT);
        std::feclearexcept(FE_ALL_EXCEPT);
        candidate->Push(input, [&](const float* pair) {
          if (new_count + 2 > after.size()) std::abort();
          after[new_count++] = pair[0];
          after[new_count++] = pair[1];
        });
        const int new_flags = std::fetestexcept(FE_ALL_EXCEPT);
        if (old_count != new_count ||
            std::memcmp(before.data(), after.data(), old_count * sizeof(float)) ||
            old_flags != new_flags || reference->outputs() != candidate->outputs()) {
          std::printf("FAIL %d -> %d frame=%u mode=%d FZ=%d flags=%d/%d\n",
                      input_rate, output_rate, frame_index, mode, flush, old_flags, new_flags);
          std::exit(1);
        }
        if (frame_index % 127 == 0 || frame_index == 137 || frame_index == 8193) {
          EqualState(*reference, *candidate);
        }
        outputs += new_count / 2;
      }
      std::printf("PASS %d -> %d mode=%d FZ=%d outputs=%llu PCM/flags/clocks/history\n",
                  input_rate, output_rate, mode, flush,
                  static_cast<unsigned long long>(outputs));
    }
  }
}
int main() {
  Compare<8192, true>(44100, 32768, 32.);
  Compare<11025, true>(32768, 44100, 32. * 32768. / 44100.);
  Compare<160, false>(44100, 48000, 32.);
  Compare<160, false>(48000, 44100, 32.);
  Compare<160, false>(48000, 48000, 32.);
  std::fesetround(FE_TONEAREST);
  SetFlush(false);
}
