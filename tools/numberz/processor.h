// Streaming original FV-1 core at its native 32768 Hz clock.
#ifndef GR1_NUMBERZ_PROCESSOR_H_
#define GR1_NUMBERZ_PROCESSOR_H_
#include "../dsp/converter.h"
#include <fv1/fv1.h>
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace gr1_numberz {
class Processor {
 public:
  static constexpr unsigned kLatency = 128;
  Processor() = default;
  Processor(const Processor&) = delete;
  Processor& operator=(const Processor&) = delete;
  ~Processor() { fv1_destroy(engine_); }
  bool Init() {
    if (engine_) return false;
    const fv1_config cfg = {32768., FV1_DELAY_REFERENCE_16};
    engine_ = fv1_create(&cfg);
    return engine_ && down_.Init(44100, 32768, 32.) &&
        up_.Init(32768, 44100, 32. * 32768. / 44100.);
  }
  // Program loading is explicit; ordinary blocks and POT changes never reset.
  bool Load(const uint8_t* bytes, size_t size) {
    if (!engine_ || !bytes || size != FV1_PROGRAM_BYTES) return false;
    for (unsigned i = 0; i < 128; ++i)
      if ((bytes[i * 4 + 3] & 31) > 0x14) return false;
    if (fv1_load_bytes(engine_, bytes, size) != FV1_OK) return false;
    down_.Reset(); up_.Reset();
    std::fill(&dry_[0][0], &dry_[0][0] + 128 * 2, 0.f);
    std::fill(&wet_[0][0], &wet_[0][0] + 256 * 2, 0.f);
    frames_ = produced_ = virtual_frames_ = 0;
    loaded_ = true;
    return true;
  }
  bool Pots(float a, float b, float c) {
    if (!engine_ || !std::isfinite(a) || !std::isfinite(b) || !std::isfinite(c)) return false;
    fv1_set_pots(engine_, a, b, c);
    return true;
  }
  // Normalized stereo, fixed/preallocated storage. No engine/audio backend.
  bool Process(const float* input, float* output, size_t frames, float mix = 1.f) {
    if (!loaded_ || !input || !output || !std::isfinite(mix) || mix < 0 || mix > 1) return false;
    for (size_t i = 0; i < frames; ++i) {
      const float pair[2] = {input[i * 2], input[i * 2 + 1]};
      const unsigned slot = frames_ & 127;
      const float dry[2] = {dry_[slot][0], dry_[slot][1]};
      dry_[slot][0] = pair[0]; dry_[slot][1] = pair[1];
      down_.Push(pair, [&](const float* in) {
        float out[2] = {};
        fv1_process_sample(engine_, in[0], in[1], &out[0], &out[1]);
        ++virtual_frames_;
        up_.Push(out, [&](const float* wet) {
          // Both FIRs contribute64 host frames. Release adds64 more;
          // dry and wet therefore share128 frames, independently of blocks.
          const unsigned target = (produced_++ + 64) & 255;
          wet_[target][0] = wet[0]; wet_[target][1] = wet[1];
        });
      });
      const unsigned at = frames_++ & 255;
      for (unsigned c = 0; c < 2; ++c) {
        output[i * 2 + c] = mix == 1 ? wet_[at][c] : mix == 0 ? dry[c]
            : dry[c] + mix * (wet_[at][c] - dry[c]);
        wet_[at][c] = 0;
      }
    }
    return true;
  }
  uint64_t virtual_frames() const { return virtual_frames_; }
  fv1_engine* engine() const { return engine_; }
 private:
  fv1_engine* engine_ = nullptr;
  bool loaded_ = false;
  gr1_dsp::Converter<2, 256, true, 0> down_;
  gr1_dsp::Converter<2, 256, true, 1> up_;
  float dry_[128][2] = {}, wet_[256][2] = {};
  uint64_t frames_ = 0, produced_ = 0, virtual_frames_ = 0;
};
} // namespace gr1_numberz
#endif
