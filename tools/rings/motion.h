// Fixed-block adapters around original Tides 2 and Marbles. No audio device,
// heap work, random global state or host callbacks in processing.
#ifndef GR1_RINGS_MOTION_H_
#define GR1_RINGS_MOTION_H_
#include "tides2/poly_slope_generator.h"
// Each firmware's generated resources use these unqualified macro names.
#undef LUT_SINE
#undef LUT_SINE_SIZE
#include "marbles/random/random_generator.h"
#include "marbles/random/random_stream.h"
#include "marbles/random/t_generator.h"
#include "marbles/random/x_y_generator.h"
#undef LUT_SINE
#undef LUT_SINE_SIZE
#include <algorithm>
#include <cmath>
#include <cstdint>

namespace gr1_motion {
constexpr size_t kBlock = 8;
struct Settings {
  uint32_t enabled, seed;
  float tides_hz, slope, shape, smoothness, shift;
  float marbles_hz, bias, spread, steps, deja_vu, jitter;
  uint32_t length;
  static Settings Default() {
    return {3, 0x4752314d, .2f, .5f, .5f, .5f, .72f,
            2.f, .5f, .65f, .35f, 0.f, .08f, 8};
  }
};
inline float clamp(float v, float lo, float hi) {
  return std::max(lo, std::min(hi, v));
}
// As with the upstream firmware's static objects, storage must be zeroed
// before construction. Init is called before the audio thread starts.
class Sources {
public:
  void Init(int rate) {
    rate_ = rate;
    cursor_ = kBlock;
    last_gates_ = 0;
    tides_.Init();
    seed_ = 0;
    Configure(Settings::Default());
  }
  void Configure(const Settings& p) {
    settings_ = p;
    if (p.seed != seed_) {
      seed_ = p.seed;
      random_.Init(seed_ ? seed_ : 1);
      stream_.Init(&random_);
      t_.Init(&stream_, rate_);
      xy_.Init(&stream_, rate_);
      // Firmware loads its saved scales after Init. Its placeholder scale
      // contains no eligible notes at high Steps values; load a real scale.
      marbles::Scale scale;
      scale.InitMajor();
      for (size_t channel = 0; channel < 4; ++channel)
        xy_.LoadScale(channel, 0, scale);
    }
    t_.set_model(marbles::T_GENERATOR_MODEL_COMPLEMENTARY_BERNOULLI);
    t_.set_range(marbles::T_GENERATOR_RANGE_1X);
    t_.set_rate(12.f * std::log2(clamp(p.marbles_hz, .01f, 10.f) / 2.f));
    t_.set_bias(clamp(p.bias, 0, 1));
    t_.set_jitter(clamp(p.jitter, 0, 1));
    t_.set_deja_vu(clamp(p.deja_vu, 0, 1));
    t_.set_length(std::max(1u, std::min(16u, p.length)));
    t_.set_pulse_width_mean(.42f);
    t_.set_pulse_width_std(0);
    x_ = {};
    x_.control_mode = marbles::CONTROL_MODE_IDENTICAL;
    x_.voltage_range = marbles::VOLTAGE_RANGE_FULL;
    x_.spread = clamp(p.spread, 0, 1);
    x_.bias = clamp(p.bias, 0, 1);
    x_.steps = clamp(p.steps, 0, 1);
    x_.deja_vu = clamp(p.deja_vu, 0, 1);
    x_.length = std::max(1u, std::min(16u, p.length));
    x_.ratio = {1, 1};
    y_ = x_;
    y_.ratio = {1, 2};
  }
  void Next(float* cv) {
    if (cursor_ == kBlock) {
      if (settings_.enabled & 1) {
        tides_.Render(tides::RAMP_MODE_LOOPING, tides::OUTPUT_MODE_SLOPE_PHASE,
            tides::RANGE_CONTROL, clamp(settings_.tides_hz, .01f, 10.f) / rate_,
            clamp(settings_.slope, 0, 1), clamp(settings_.shape, 0, 1),
            clamp(settings_.smoothness, 0, 1), clamp(settings_.shift, 0, 1),
            flags_, nullptr, tides_buffer_, kBlock);
      }
      if (settings_.enabled & 2) {
        marbles::Ramps ramps = {external_, master_, {slave_a_, slave_b_}};
        t_.Process(false, flags_, ramps, gates_, kBlock);
        xy_.Process(marbles::CLOCK_SOURCE_INTERNAL_T1_T2_T3, x_, y_, flags_,
                    ramps, marbles_buffer_, kBlock);
      }
      cursor_ = 0;
    }
    for (size_t lane = 0; lane < 4; ++lane) {
      // Upstream looping Tides emits -5..+5 V. Normalize before the host's
      // -1..+1 safety clamp, just as Marbles' voltage output is scaled below.
      const float a = tides_buffer_[cursor_].channel[lane] * .2f;
      const float b = marbles_buffer_[cursor_ * 4 + lane] * .2f;
      cv[lane] = (settings_.enabled & 1)
          ? (std::isfinite(a) ? clamp(a, -1, 1) : a) : 0;
      cv[lane + 4] = (settings_.enabled & 2)
          ? (std::isfinite(b) ? clamp(b, -1, 1) : b) : 0;
    }
    // Same T1/T2/T3 mapping as the pinned firmware gate-output loop.
    last_gates_ = (settings_.enabled & 2)
        ? uint32_t(gates_[cursor_ * 2])
            | (uint32_t(master_[cursor_] < .5f) << 1)
            | (uint32_t(gates_[cursor_ * 2 + 1]) << 2)
        : 0;
    ++cursor_;
  }
  uint32_t gates() const { return last_gates_; }
private:
  uint32_t last_gates_;
  int rate_;
  size_t cursor_;
  uint32_t seed_;
  Settings settings_;
  tides::PolySlopeGenerator tides_;
  marbles::RandomGenerator random_;
  marbles::RandomStream stream_;
  marbles::TGenerator t_;
  marbles::XYGenerator xy_;
  marbles::GroupSettings x_, y_;
  stmlib::GateFlags flags_[kBlock];
  tides::PolySlopeGenerator::OutputSample tides_buffer_[kBlock];
  float external_[kBlock], master_[kBlock], slave_a_[kBlock], slave_b_[kBlock];
  bool gates_[kBlock * 2];
  float marbles_buffer_[kBlock * 4];
};
} // namespace gr1_motion
#endif
