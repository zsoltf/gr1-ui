// Software audio stage around the original Streams control algorithms.
// The analogue VCFA is modelled here; this is not a hardware-exact emulation.
#ifndef GR1_STREAMS_ADAPTER_H_
#define GR1_STREAMS_ADAPTER_H_

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstring>
#include "streams/compressor.h"
#include "streams/vactrol.h"
#include "streams/follower.h"

namespace gr1 {

class Streams {
 public:
  enum Mode { Compressor, Vactrol, Follower };
  struct Settings {
    Mode mode = Compressor;
    float shape = 0.5f;
    float amount = 0.25f;
    float curve = 1.0f;  // 0 linear, 1 exponential; compressor uses exponential.
    float level = 1.0f;
    float excite_gain = 1.0f;  // EXCITE sensitivity only; never amplifies audio.
    bool bypass = true;
  };
  struct Meter {
    float gain = 1.0f;
    float cutoff = 0.0f;
    uint16_t gain_code = 32767;
    uint16_t frequency_code = 65535;
  };
  static constexpr float kSampleRate = 44100.0f;
  static constexpr uint32_t kControllerRate = 31089;

  // Call before synthesis: the lookup tables are prepared only here.
  void Init() {
    curves_ = &Curves::Get();
    for (auto& channel : channels_) channel.Init();
    phase_ = 0;
    clock_ticks_ = 0;
  }
  bool Configure(unsigned channel, const Settings& settings, int32_t* globals = nullptr) {
    if (channel >= channels_.size() || settings.mode < Compressor || settings.mode > Follower ||
        !Unit(settings.shape) || !Unit(settings.amount) || !Unit(settings.curve) ||
        !std::isfinite(settings.level) || settings.level < 0.0f || settings.level > 2.0f ||
        !std::isfinite(settings.excite_gain) || settings.excite_gain < 1.0f ||
        settings.excite_gain > 64.0f) return false;
    auto& c = channels_[channel];
    if (settings.mode != c.settings.mode) {
      c.ResetControllers();
      c.meter = Meter();
      if (settings.mode != Compressor) c.meter.gain_code = 0;
    }
    c.settings = settings;
    UpdateGain(c);
    int32_t p[2] = {static_cast<int32_t>(settings.shape * 65535.0f + 0.5f),
                    static_cast<int32_t>(settings.amount * 65535.0f + 0.5f)};
    switch (settings.mode) {
      case Compressor: c.compressor.Configure(false, p, globals); break;
      case Vactrol: c.vactrol.Configure(false, p, globals); break;
      case Follower: c.follower.Configure(false, p, globals); break;
    }
    return true;
  }
  // Interleaved stereo. No allocation, table construction, locks or I/O here.
  void Process(float* audio, size_t frames, uint32_t gates = 0, const uint32_t* excite_masks = nullptr) {
    for (size_t n = 0; n < frames; ++n) {
      phase_ += kControllerRate;
      const bool tick = phase_ >= 44100;
      if (tick) { phase_ -= 44100; ++clock_ticks_; }
      // A controller tick lies within the last input-sample interval.
      const float fraction = tick ? (1.0f - static_cast<float>(phase_) / kControllerRate) : 0.0f;
      for (unsigned side = 0; side < 2; ++side) {
        auto& c = channels_[side];
        const float in = audio[n * 2 + side];
        if (c.settings.bypass) continue;  // Exact steady dry path.
        // Five-millisecond slew, independent of callback partitioning.
        c.excite_gain += .004524887f * (c.settings.excite_gain - c.excite_gain);
        const float analysis = std::isfinite(in) ? std::max(-1.0f, std::min(1.0f, in)) : 0.0f;
        // The schematic's ADC paths have 20k/1nF feedback: about 8kHz.
        c.analysis = Quiet(c.analysis + curves_->analysis_coefficient * (analysis - c.analysis));
        if (tick) {
          const float sample = c.previous_analysis + fraction * (c.analysis - c.previous_analysis);
          const int16_t pcm = static_cast<int16_t>(std::max(-32767.0f, std::min(32767.0f, sample * 32767.0f)));
          const bool patched = excite_masks && excite_masks[side];
          const int16_t external = patched && (gates & excite_masks[side]) ? 32767 : 0;
          const int16_t excite = patched ? external : static_cast<int16_t>(std::max(-32767.0f,
              std::min(32767.0f, float(pcm) * c.excite_gain)));
          uint16_t gain = 0, frequency = 65535;
          switch (c.settings.mode) {
            // Without an EXCITE cable, compressor meters its own audio.
            case Compressor: c.compressor.Process(pcm, external, &gain, &frequency); break;
            // Empty EXCITE sockets normalize to audio; patched gates replace that input.
            case Vactrol: c.vactrol.Process(pcm, excite, &gain, &frequency); break;
            case Follower: c.follower.Process(pcm, excite, &gain, &frequency); break;
          }
          if (gain != c.meter.gain_code) {
            c.meter.gain_code = gain;
            UpdateGain(c);
          }
          // Original PWM driver: 1/16 smoothing at the controller rate, 10 bits.
          c.pwm += (65535 - static_cast<int32_t>(frequency) - c.pwm) >> 4;
          const unsigned at = static_cast<unsigned>(c.pwm) >> 6;
          c.coefficient = curves_->pole_coefficient[at];
          c.meter.cutoff = curves_->cutoff[at];
          c.meter.frequency_code = frequency;
        }
        c.previous_analysis = c.analysis;
        // VCA precedes two non-resonant one-pole filters in the schematic.
        const float amplified = (std::isfinite(in) ? in : 0.0f) * c.meter.gain;
        c.pole[0] = Quiet(c.pole[0] + c.coefficient * (amplified - c.pole[0]));
        c.pole[1] = Quiet(c.pole[1] + c.coefficient * (c.pole[0] - c.pole[1]));
        audio[n * 2 + side] = c.pole[1];
      }
    }
  }
  uint64_t clock_ticks() const { return clock_ticks_; }
  Meter meter(unsigned channel) const { return channels_[channel].meter; }

 private:
  // Tails below -400dB need not enter the FPU denormal range on the Pi.
  static float Quiet(float v) { return std::abs(v) < 1e-20f ? 0.0f : v; }
  static bool Unit(float v) { return std::isfinite(v) && v >= 0.0f && v <= 1.0f; }
  struct Curves {
    std::array<float, 65536> exponential_gain;
    std::array<float, 1024> pole_coefficient;
    std::array<float, 1024> cutoff;
    float analysis_coefficient;
    Curves() {
      constexpr float tau = 6.283185307179586f;
      analysis_coefficient = 1.0f - std::exp(-tau * (1.0f / (tau * 20000.0f * 1e-9f)) / kSampleRate);
      for (unsigned n = 0; n < exponential_gain.size(); ++n) {
        // Original compressor's gain conversion. The model's +20dB ceiling
        // bounds unused DAC extremes; normal firmware makeup remains below it.
        const float db = std::min(20.0f, (static_cast<float>(n) - 32767.0f) * (1.55f / 256.0f));
        exponential_gain[n] = std::pow(10.0f, db / 20.0f);
      }
      for (unsigned n = 0; n < cutoff.size(); ++n) {
        // V2164 nominal -33mV/dB; each filter's 100k/33pF pole at unity.
        const float volts = 3.3f * static_cast<float>(n) / 1023.0f;
        cutoff[n] = (1.0f / (tau * 100000.0f * 33e-12f)) * std::pow(10.0f, -volts / (20.0f * 0.033f));
        pole_coefficient[n] = 1.0f - std::exp(-tau * cutoff[n] / kSampleRate);
      }
    }
    static const Curves& Get() { static const Curves curves; return curves; }
  };
  struct Channel {
    streams::Compressor compressor;
    streams::Vactrol vactrol;
    streams::Follower follower;
    Settings settings;
    Meter meter;
    float analysis = 0.0f, previous_analysis = 0.0f;
    float excite_gain = 1.0f;
    float pole[2] = {0.0f, 0.0f};
    float coefficient = 1.0f;
    int32_t pwm = 0;
    void ResetControllers() {
      // The firmware's processors are globals in zeroed BSS. Init alone does
      // not initialise every member; recreate that storage contract explicitly.
      std::memset(&compressor, 0, sizeof(compressor));
      std::memset(&vactrol, 0, sizeof(vactrol));
      std::memset(&follower, 0, sizeof(follower));
      compressor.Init(); vactrol.Init(); follower.Init();
    }
    void Init() {
      ResetControllers(); settings = Settings(); meter = Meter();
      analysis = previous_analysis = 0.0f;
      excite_gain = 1.0f;
      pole[0] = pole[1] = 0.0f; coefficient = 1.0f; pwm = 0;
    }
  };
  void UpdateGain(Channel& c) const {
    const auto gain = c.meter.gain_code;
    const float linear = static_cast<float>(gain) / 32767.0f;
    c.meter.gain = (linear + (curves_->exponential_gain[gain] - linear) * c.settings.curve) * c.settings.level;
  }
  std::array<Channel, 2> channels_;
  const Curves* curves_ = nullptr;
  uint32_t phase_ = 0;
  uint64_t clock_ticks_ = 0;
};
}  // namespace gr1
#endif
