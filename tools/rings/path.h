// Streaming transport shared by the silent probe and optional Rust-host insert.
// Original Rings DSP is built separately under its upstream MIT license.
#ifndef GR1_RINGS_PATH_H_
#define GR1_RINGS_PATH_H_
#include "../dsp/converter.h"
#include "rings/dsp/part.h"
#include "rings/dsp/strummer.h"
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <new>

namespace gr1_rings {
constexpr double kPi = 3.14159265358979323846;
struct Stereo {
  float l, r;
};

using gr1_dsp::Converter;

// Fixed 128 host-frame transport latency at either host rate. The converters
// contribute 64 host frames; scheduled release contributes another 64. The
// dry stereo pair is delayed exactly 128 frames without filtering/mono fold.
// Wet excitation is (L+R)/2; Rings out/aux become wet L/R. These are explicit
// transport semantics, shared with the optional master insert.
class Path {
public:
  static constexpr int kLatency = 128;
  bool Init(int rate, int model, int voices, bool internal,
            bool identity = false) {
    if ((rate != 44100 && rate != 48000) || model < 0 || model > 2 ||
        (voices != 1 && voices != 2 && voices != 4))
      return false;
    rate_ = rate;
    slew_step_ = 1.0f / (0.005f * static_cast<float>(rate));
    identity_ = identity;
    internal_ = internal;
    up_.Init(rate, 48000, 32);
    down_.Init(48000, rate, 32.0 * 48000 / rate);
    model_ = model;
    voices_ = voices;
    patch_ = {.35f, .65f, .7f, .3f};
    note_ = 48;
    live_ = false;
    width_ = width_target_ = 1.f;
    Reset();
    return true;
  }
  // Keep prepared FIR coefficients; no trigonometric table rebuild on enable.
  void Reset() {
    up_.Reset();
    down_.Reset();
    std::fill(dry_, dry_ + 128, Stereo{});
    std::fill(wet_, wet_ + 256, Stereo{});
    frames_ = produced_ = blocks_ = 0;
    fill_ = 0;
    missed_ = 0;
    high_water_ = 0;
    mix_ = target_ = 0;
    trigger_mask_ = trigger_head_ = trigger_count_ = external_strums_ = trigger_overflow_ = 0;
    part_.~Part();
    std::memset(static_cast<void *>(&part_), 0, sizeof(part_));
    new (&part_) rings::Part;
    std::memset(reverb_, 0, sizeof(reverb_));
    part_.Init(reverb_);
    part_.set_model(static_cast<rings::ResonatorModel>(model_));
    part_.set_polyphony(voices_);
    strummer_.~Strummer();
    std::memset(static_cast<void *>(&strummer_), 0, sizeof(strummer_));
    new (&strummer_) rings::Strummer;
    strummer_.Init(.01f, 48000.0f / 24);
  }
  void Configure(int model, int voices, float note, const rings::Patch &patch) {
    if (model != model_) {
      model_ = model;
      part_.set_model(static_cast<rings::ResonatorModel>(model));
    }
    if (voices != voices_) {
      voices_ = voices;
      part_.set_polyphony(voices);
    }
    note_ = note;
    patch_ = patch;
    live_ = true;
  }
  void SetMix(float wet, bool bypass) {
    target_ = bypass ? 0.0f : std::max(0.0f, std::min(1.0f, wet));
  }
  void SetWidth(float width) {
    width_target_ = std::max(0.f, std::min(1.f, width));
  }
  // Gates arrive on the host sample clock. Keep distinct rising events until
  // Rings can consume them, one per 24-sample render; simultaneous lanes share
  // one event. Route removal filters pending events by their original identity.
  void SetTriggerMask(uint32_t mask) {
    trigger_mask_ = mask & 7;
    if (!trigger_mask_) trigger_head_ = trigger_count_ = 0;
  }
  void Trigger(uint32_t rising) {
    rising &= trigger_mask_;
    if (!rising) return;
    if (trigger_count_ == 8) { ++trigger_overflow_; return; }
    trigger_queue_[(trigger_head_ + trigger_count_) % 8] = rising;
    ++trigger_count_;
  }
  uint32_t external_strums() const { return external_strums_; }
  uint32_t trigger_overflow() const { return trigger_overflow_; }
  // Init/SetMix/Process have one caller; this is not a concurrent control API.
  // Arbitrary callback sizes, including zero and in-place buffers. Bypass
  // keeps the DSP warm and the latency constant; a 5 ms linear slew avoids
  // a discontinuous dry/wet jump. No locks, I/O, allocation or audio devices.
  void Process(const Stereo *input, Stereo *output, int count) {
    for (int i = 0; i < count; ++i) {
      Stereo source = input[i];
      float pair[2] = {source.l, source.r};
      up_.Push(pair, [&](const float *f) {
        block_[fill_++] = {f[0], f[1]};
        if (fill_ == 24)
          Render();
      });
      Stereo wet = {};
      if (frames_ >= 64) {
        uint64_t index = frames_ - 64;
        if (index < produced_)
          wet = wet_[index % 256];
        else
          ++missed_;
      }
      raw_ = wet;
      Stereo dry = dry_[frames_ % 128];
      dry_[frames_ % 128] = source;
      const float step = slew_step_;
      if (width_ != width_target_)
        width_ += std::max(-step, std::min(step, width_target_ - width_));
      if (width_ != 1.f) {
        const float mid = (wet.l + wet.r) * .5f;
        const float side = (wet.l - wet.r) * (.5f * width_);
        wet = {mid + side, mid - side};
      }
      if (mix_ != target_)
        mix_ += std::max(-step, std::min(step, target_ - mix_));
      if (mix_ == 0)
        output[i] = dry;
      else if (mix_ == 1)
        output[i] = wet;
      else
        output[i] = {dry.l + mix_ * (wet.l - dry.l),
                     dry.r + mix_ * (wet.r - dry.r)};
      ++frames_;
    }
  }
  Stereo raw() const { return raw_; }
  uint64_t produced() const { return produced_; }
  uint64_t blocks() const { return blocks_; }
  uint64_t missed() const { return missed_; }
  int high_water() const { return high_water_; }

private:
  void Render() {
    float mono[24], out[24], aux[24];
    for (int i = 0; i < 24; ++i)
      mono[i] = (block_[i].l + block_[i].r) * 0.5f;
    rings::Patch patch = patch_;
    rings::PerformanceState state = {};
    state.internal_exciter = internal_;
    state.note = note_;
    state.strum = !live_ && blocks_ % 1000 == 0;
    if (live_) {
      state.internal_strum = true;
      state.internal_note = true;
      strummer_.Process(mono, 24, &state);
    }
    while (trigger_count_) {
      const uint32_t source = trigger_queue_[trigger_head_];
      trigger_head_ = (trigger_head_ + 1) % 8;
      --trigger_count_;
      if (source & trigger_mask_) {
        // Apply after Strummer: its onset/inhibit history stays unchanged and
        // cannot erase an explicit external rising edge.
        state.strum = true;
        ++external_strums_;
        break;
      }
    }
    if (!identity_)
      part_.Process(state, patch, mono, out, aux, 24);
    for (int i = 0; i < 24; ++i) {
      float pair[2] = {identity_ ? block_[i].l : out[i],
                       identity_ ? block_[i].r : aux[i]};
      down_.Push(pair, [&](const float *f) {
        wet_[produced_++ % 256] = {f[0], f[1]};
      });
    }
    int queued =
        static_cast<int>(produced_ - (frames_ > 64 ? frames_ - 64 : 0));
    high_water_ = std::max(high_water_, queued);
    ++blocks_;
    fill_ = 0;
  }
  int rate_, fill_, high_water_;
  bool internal_, identity_;
  float mix_, target_, width_, width_target_, slew_step_ = 1.0f / (0.005f * 44100.0f);
  uint64_t frames_, produced_, blocks_, missed_;
  Converter<2> up_, down_;
  Stereo raw_{};
  Stereo dry_[128], wet_[256], block_[24];
  int model_, voices_;
  float note_;
  bool live_;
  uint32_t trigger_mask_, trigger_head_, trigger_count_;
  uint32_t external_strums_, trigger_overflow_, trigger_queue_[8];
  rings::Patch patch_;
  rings::Strummer strummer_;
  rings::Part part_;
  uint16_t reverb_[32768];
};
} // namespace gr1_rings
#endif
