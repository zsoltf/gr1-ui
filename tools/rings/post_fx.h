// Fixed stereo post-Resonate chain. The callback owns every mutable state.
// Public Mutable DSP remains separately pinned and attributed by build.py.
#ifndef GR1_POST_FX_H_
#define GR1_POST_FX_H_
#include "path.h"
#undef LUT_SINE
#undef LUT_SINE_SIZE
#include "streams_adapter.h"
#include "../numberz/processor.h"
#include "programs.h"
#include <cstring>
#include <memory>
#include "bands.h"
#include "rings/dsp/fx/fx_engine.h"

namespace gr1 {

// Griesinger/Dattorro reverb from Emilie Gillet's MIT-licensed Rings DSP
// (rings/dsp/fx/reverb.h), with delay-line lengths and LFO rates scaled from
// 48 kHz to the host's native 44.1 kHz clock so no rate converters run around it.
class Reverb44k {
 public:
  void Init(uint16_t* buffer) {
    engine_.Init(buffer);
    engine_.SetLFOFrequency(rings::LFO_1, 0.5f / 44100.0f);
    engine_.SetLFOFrequency(rings::LFO_2, 0.3f / 44100.0f);
    lp_ = 0.7f;
    diffusion_ = 0.625f;
    input_gain_ = 0.2f;
    reverb_time_ = 0.65f;
    lp_decay_1_ = 0.0f;
    lp_decay_2_ = 0.0f;
  }
  void set_input_gain(float input_gain) { input_gain_ = input_gain; }
  void set_time(float reverb_time) { reverb_time_ = reverb_time; }
  void set_diffusion(float diffusion) { diffusion_ = diffusion; }
  void set_lp(float lp) { lp_ = lp; }

  template <class MixFn>
  void ProcessFrames(float* audio, size_t frames, MixFn&& mix_fn) {
    using E = rings::FxEngine<32768, rings::FORMAT_16_BIT>;
    using Memory = E::Reserve<138,
      E::Reserve<197,
      E::Reserve<293,
      E::Reserve<484,
      E::Reserve<2005,
      E::Reserve<2471,
      E::Reserve<4135,
      E::Reserve<2320,
      E::Reserve<2018,
      E::Reserve<5799>>>>>>>>>>;
    E::DelayLine<Memory, 0> ap1;
    E::DelayLine<Memory, 1> ap2;
    E::DelayLine<Memory, 2> ap3;
    E::DelayLine<Memory, 3> ap4;
    E::DelayLine<Memory, 4> dap1a;
    E::DelayLine<Memory, 5> dap1b;
    E::DelayLine<Memory, 6> del1;
    E::DelayLine<Memory, 7> dap2a;
    E::DelayLine<Memory, 8> dap2b;
    E::DelayLine<Memory, 9> del2;
    E::Context c;

    const float kap = diffusion_;
    const float klp = lp_;
    const float krt = reverb_time_;
    const float gain = input_gain_;
    float lp_1 = lp_decay_1_;
    float lp_2 = lp_decay_2_;

    for (size_t n = 0; n < frames; ++n) {
      float wet_l = 0.0f, wet_r = 0.0f, apout = 0.0f;
      float* pair = audio + n * 2;
      engine_.Start(&c);
      c.Read(pair[0] + pair[1], gain);

      c.Read(ap1 TAIL, kap);
      c.WriteAllPass(ap1, -kap);
      c.Read(ap2 TAIL, kap);
      c.WriteAllPass(ap2, -kap);
      c.Read(ap3 TAIL, kap);
      c.WriteAllPass(ap3, -kap);
      c.Read(ap4 TAIL, kap);
      c.WriteAllPass(ap4, -kap);
      c.Write(apout);

      c.Load(apout);
      c.Interpolate(del2, 5752.0f, rings::LFO_2, 45.9375f, krt);
      c.Lp(lp_1, klp);
      c.Read(dap1a TAIL, -kap);
      c.WriteAllPass(dap1a, kap);
      c.Read(dap1b TAIL, kap);
      c.WriteAllPass(dap1b, -kap);
      c.Write(del1, 2.0f);
      c.Write(wet_l, 0.0f);

      c.Load(apout);
      c.Interpolate(del1, 4097.0f, rings::LFO_1, 36.75f, krt);
      c.Lp(lp_2, klp);
      c.Read(dap2a TAIL, kap);
      c.WriteAllPass(dap2a, -kap);
      c.Read(dap2b TAIL, -kap);
      c.WriteAllPass(dap2b, kap);
      c.Write(del2, 2.0f);
      c.Write(wet_r, 0.0f);

      mix_fn(pair, wet_l, wet_r);
    }

    lp_decay_1_ = lp_1;
    lp_decay_2_ = lp_2;
  }

 private:
  rings::FxEngine<32768, rings::FORMAT_16_BIT> engine_;
  float input_gain_ = 0.2f;
  float reverb_time_ = 0.65f;
  float diffusion_ = 0.625f;
  float lp_ = 0.7f;
  float lp_decay_1_ = 0.0f;
  float lp_decay_2_ = 0.0f;
};

struct PostSettings {
  uint32_t enabled = 0;  // Streams, drive/noise, delay, reverb, Bands.
  uint32_t mode[2] = {0, 0};
  float shape[2] = {.5f, .5f}, amount[2] = {.25f, .25f};
  float curve[2] = {1.f, 1.f}, level[2] = {1.f, 1.f};
  float drive = .25f, noise = 0.f, drive_mix = 1.f;
  float delay_ms = 300.f, feedback = .35f, delay_mix = .25f;
  float reverb_time = .65f, damping = .5f, reverb_mix = .25f;
  float frequency[3] = {125.f, 693.f, 3834.f};
  float resonance[3] = {.5f, .5f, .5f}, band_level[3] = {1.f, 1.f, 1.f};
  float band_mix = 1.f;
  float noise_hz = 40.f * std::pow(300.f, .8f);
  uint32_t streams_link = 0;
  float excite_gain = 15.8489319f;  // +24dB detector sensitivity, not audio gain.
  uint32_t noise_filter = 0;  // Existing two-pole LP, or unity-peak TPT BP (Q=1).
  uint32_t numberz_program = 0;
  float numberz_pots[3] = {.4f, .6f, .65f};
  float numberz_mix = 1.f;
};
static_assert(sizeof(PostSettings) == 156, "post-effects ABI");

// One FV-1 stage owner, shared by the legacy chain and every graph instance.
class NumberZStage {
 public:
  bool Init() {
    numberz_.reset(new (std::nothrow) gr1_numberz::Processor);
    if (!numberz_ || !numberz_->Init() || !numberz_->Load(gr1_numberz::kPrograms[0], 512)) return false;
    numberz_mix_ = settings_.numberz_mix;
    numberz_target_ = numberz_mix_; numberz_step_ = 0.f; numberz_ramp_ = 0;
    numberz_program_ = numberz_warm_ = 0;
    fade_ = 0.f; configured_ = false; return true;
  }
  bool Configure(const PostSettings& s) {
    if (configured_ && s.enabled == settings_.enabled &&
        s.numberz_program == settings_.numberz_program &&
        s.numberz_program == numberz_program_ &&
        s.numberz_mix == settings_.numberz_mix &&
        s.numberz_pots[0] == settings_.numberz_pots[0] &&
        s.numberz_pots[1] == settings_.numberz_pots[1] &&
        s.numberz_pots[2] == settings_.numberz_pots[2]) {
      return true;
    }
    if (!(settings_.enabled & 32) && fade_ == 0.f) {
      numberz_mix_ = numberz_target_ = s.numberz_mix;
      numberz_ramp_ = 0;
    } else if (s.numberz_mix != settings_.numberz_mix) {
      numberz_target_ = s.numberz_mix;
      numberz_ramp_ = 882;
      numberz_step_ = (numberz_target_ - numberz_mix_) / float(numberz_ramp_);
    }
    // A live program change first fades to bypass. Keep the old program's
    // controls until the replacement loads; rapid choices resolve to latest.
    if (s.numberz_program != numberz_program_ && fade_ == 0.f &&
        !LoadNumberz(s.numberz_program)) return false;
    if (s.numberz_program == numberz_program_)
      numberz_->Pots(s.numberz_pots[0], s.numberz_pots[1], s.numberz_pots[2]);
    settings_ = s; configured_ = true; return true;
  }
  bool steady() const {
    return settings_.numberz_program == numberz_program_ &&
           numberz_ramp_ == 0 && numberz_warm_ == 0 &&
           fade_ == float((settings_.enabled >> 5) & 1);
  }
  void Begin() {
    if (steady()) return;
    if (settings_.numberz_program != numberz_program_ && fade_ == 0.f &&
        LoadNumberz(settings_.numberz_program))
      numberz_->Pots(settings_.numberz_pots[0], settings_.numberz_pots[1], settings_.numberz_pots[2]);
    if (numberz_ramp_) {
      numberz_mix_ = --numberz_ramp_ ? numberz_mix_ + numberz_step_ : numberz_target_;
    }
    const float target = (settings_.numberz_program != numberz_program_ || numberz_warm_) ? 0.f : float((settings_.enabled >> 5) & 1);
    constexpr float step = 1.f / (44100.f * .005f);
    fade_ += std::max(-step, std::min(step, target - fade_));
  }
  void Process(float* pair) {
    if ((fade_ || (numberz_warm_ && (settings_.enabled & 32)))) {
      float wet[2];
      numberz_->Process(pair, wet, 1, numberz_mix_);
      if (numberz_warm_) --numberz_warm_;
      for (unsigned c = 0; c < 2; ++c) Blend(pair[c], wet[c], fade_);
    }
  }
  void ProcessSteadyBlock(float* audio, size_t frames) {
    if (fade_ == 1.f) {
      numberz_->Process(audio, audio, frames, numberz_mix_);
    }
  }
  bool active() const { return (settings_.enabled & 32) || fade_; }
 private:
  bool LoadNumberz(unsigned program) {
    if (!numberz_->Load(gr1_numberz::kPrograms[program], 512)) return false;
    numberz_program_ = program;
    // Fill the new converter's aligned dry/wet path while fully bypassed.
    numberz_warm_ = gr1_numberz::Processor::kLatency;
    return true;
  }
  static void Blend(float& dry, float wet, float amount) {
    if (amount == 1.f) dry = wet;
    else if (amount != 0.f) dry += amount * (wet - dry);
  }
  PostSettings settings_;
  bool configured_ = false;
  float fade_ = 0.f;
  std::unique_ptr<gr1_numberz::Processor> numberz_;
  float numberz_mix_ = 1.f, numberz_target_ = 1.f, numberz_step_ = 0.f;
  unsigned numberz_ramp_ = 0;
  unsigned numberz_program_ = 0, numberz_warm_ = 0;
};

class PostFx {
 public:
  bool Init() {
    if (!numberz_.Init()) return false;
    streams_.Init();
    bands_.Init();
    std::memset(delay_, 0, sizeof(delay_));
    std::memset(reverb_memory_, 0, sizeof(reverb_memory_));
    std::memset(&reverb_, 0, sizeof(reverb_));
    reverb_.Init(reverb_memory_);
    reverb_.set_input_gain(.2f);
    reverb_.set_diffusion(.625f);
    write_ = 0;
    configured_ = false;
    std::fill(fade_, fade_ + 5, 0.f);
    delay_frames_ = settings_.delay_ms * 44.1f;
    reverb_mix_ = reverb_target_ = settings_.reverb_mix;
    reverb_step_ = 0.f; reverb_ramp_ = 0;
    std::memset(noise_pole_, 0, sizeof(noise_pole_));
    noise_coefficient_ = noise_target_ = NoiseCoefficient(settings_.noise_hz);
    std::memset(noise_bp_, 0, sizeof(noise_bp_));
    noise_g_ = noise_g_target_ = NoiseG(settings_.noise_hz);
    noise_h_ = 1.f / (1.f + noise_g_ + noise_g_ * noise_g_);
    noise_mode_mix_ = 0.f;
    random_[0] = 0x92d68ca2; random_[1] = 0x53a9b4fb;
    return true;
  }
  static bool Valid(const PostSettings& s) {
    if (s.enabled > 63 || s.mode[0] > 2 || s.mode[1] > 2 || s.streams_link > 1 || s.noise_filter > 1 ||
        (s.streams_link && s.mode[0] != s.mode[1]) ||
        !Range(s.excite_gain, 1.f, 64.f)) return false;
    for (unsigned c = 0; c < 2; ++c)
      if (!Unit(s.shape[c]) || !Unit(s.amount[c]) || !Unit(s.curve[c]) ||
          !Range(s.level[c], 0.f, 2.f)) return false;
    for (unsigned b = 0; b < 3; ++b)
      if (!Range(s.frequency[b], 40.f, 12000.f) || !Unit(s.resonance[b]) || !Unit(s.band_level[b])) return false;
    if (s.numberz_program >= gr1_numberz::kProgramCount || !Unit(s.numberz_mix)) return false;
    for (float v : s.numberz_pots) if (!Unit(v)) return false;
    if (!Unit(s.band_mix) || !Range(s.noise_hz, 40.f, 12000.f)) return false;
    return Unit(s.drive) && Unit(s.noise) && Unit(s.drive_mix) &&
      Range(s.delay_ms, 10.f, 2000.f) && Range(s.feedback, 0.f, .95f) &&
      Unit(s.delay_mix) && Range(s.reverb_time, 0.f, .98f) &&
      Unit(s.damping) && Unit(s.reverb_mix);
  }
  bool Configure(const PostSettings& s) {
    if (configured_ && std::memcmp(&settings_, &s, sizeof(PostSettings)) == 0) {
      return numberz_.Configure(s);
    }
    if (!Valid(s)) return false;
    if (!numberz_.Configure(s)) return false;
    if (!configured_ || s.noise_hz != settings_.noise_hz) {
      noise_target_ = NoiseCoefficient(s.noise_hz);
      noise_g_target_ = NoiseG(s.noise_hz);
    }
    if (configured_ && s.reverb_mix != settings_.reverb_mix) {
      reverb_target_ = s.reverb_mix;
      reverb_ramp_ = 882;  // 20ms at the host's 44.1kHz, independent of blocks.
      reverb_step_ = (reverb_target_ - reverb_mix_) / float(reverb_ramp_);
    } else if (!configured_) {
      reverb_mix_ = reverb_target_ = s.reverb_mix;
      reverb_ramp_ = 0; reverb_step_ = 0.f;
    }
    settings_ = s;
    configured_ = true;
    // Original Streams linked controls: four global pots feed both separate
    // controller instances. Their audio analyses and gain states never merge.
    int32_t globals[4] = {int32_t(s.shape[0] * 65535.f + .5f),
        int32_t(s.amount[0] * 65535.f + .5f), int32_t(s.shape[1] * 65535.f + .5f),
        int32_t(s.amount[1] * 65535.f + .5f)};
    for (unsigned c = 0; c < 2; ++c) {
      Streams::Settings sc;
      sc.mode = static_cast<Streams::Mode>(s.mode[c]);
      sc.shape = s.shape[c]; sc.amount = s.amount[c];
      sc.curve = s.curve[c]; sc.level = s.level[c]; sc.bypass = false;
      sc.excite_gain = s.excite_gain;
      streams_.Configure(c, sc, s.streams_link ? globals : nullptr);
    }
    bands_.Configure(s.frequency, s.resonance, s.band_level);
    reverb_.set_time(s.reverb_time);
    // Match the continuous-time damping pole of Rings's 48kHz LP at 44.1kHz.
    const float lp_48 = .95f - .9f * s.damping;
    reverb_.set_lp(1.f - std::pow(1.f - lp_48, 48000.f / 44100.f));
    return true;
  }
  bool active() const {
    return settings_.enabled || fade_[0] || fade_[1] || fade_[2] || fade_[3] || fade_[4] || numberz_.active();
  }
  bool steady() const {
    if (reverb_ramp_ != 0 || !numberz_.steady()) return false;
    for (unsigned stage = 0; stage < 5; ++stage) {
      if (fade_[stage] != float((settings_.enabled >> stage) & 1)) return false;
    }
    return true;
  }
  // Normalized interleaved stereo, any partition. Zero/all-off is bit-exact.
  // All storage/tables exist before audio; no allocation, I/O or locks.
  // Only an explicit program change resets NumberZ, at zero stage gain.
  void Process(float* audio, size_t frames, uint32_t gates = 0, const uint32_t* excite_masks = nullptr) {
    if (!active() || frames == 0) return;
    if (!steady()) {
      for (size_t n = 0; n < frames; ++n) {
        Begin();
        for (unsigned stage : {0u, 4u, 1u, 5u, 2u, 3u})
          Stage(audio + n * 2, stage, gates, excite_masks);
      }
      return;
    }
    // All enable fades and mix ramps are settled: process stage-by-stage over
    // the full block for I-cache/D-cache locality with bit-exact equivalence.
    if (fade_[0] == 1.f) {
      streams_.Process(audio, frames, gates, excite_masks);
    }
    if (fade_[4] == 1.f) {
      const float mix = settings_.band_mix;
      for (size_t n = 0; n < frames; ++n) {
        float* pair = audio + n * 2;
        float wet[2] = {pair[0], pair[1]};
        bands_.Process(wet);
        Blend(pair[0], wet[0], mix);
        Blend(pair[1], wet[1], mix);
      }
    }
    if (fade_[1] == 1.f) {
      const float gain = 1.f + 31.f * settings_.drive * settings_.drive;
      const float mix = settings_.drive_mix;
      for (size_t n = 0; n < frames; ++n) {
        ProcessGrimeSample(audio + n * 2, gain, mix);
      }
    }
    numberz_.ProcessSteadyBlock(audio, frames);
    if (fade_[2] == 1.f) {
      const float target = settings_.delay_ms * 44.1f;
      const float feedback = settings_.feedback;
      const float mix = settings_.delay_mix;
      for (size_t n = 0; n < frames; ++n) {
        ProcessDelaySample(audio + n * 2, target, feedback, mix);
      }
    }
    if (fade_[3] == 1.f) {
      const float mix = reverb_mix_;
      reverb_.ProcessFrames(audio, frames, [mix](float* pair, float wet_l, float wet_r) {
        Blend(pair[0], wet_l, mix);
        Blend(pair[1], wet_r, mix);
      });
    }
  }
  void Begin() {
    if (steady()) return;
    constexpr float step = 1.f / (44100.f * .005f);
    numberz_.Begin();
    if (reverb_ramp_) {
      reverb_mix_ = --reverb_ramp_ ? reverb_mix_ + reverb_step_ : reverb_target_;
    }
    for (unsigned stage = 0; stage < 5; ++stage) {
      const float target = float((settings_.enabled >> stage) & 1);
      fade_[stage] += std::max(-step, std::min(step, target - fade_[stage]));
    }
  }
  void Stage(float* pair, unsigned stage, uint32_t gates = 0, const uint32_t* excite_masks = nullptr) {
    if (stage == 0 && fade_[0]) {
      float wet[2] = {pair[0], pair[1]};
      streams_.Process(wet, 1, gates, excite_masks);
      for (unsigned c = 0; c < 2; ++c) Blend(pair[c], wet[c], fade_[0]);
    }
    if (stage == 4 && fade_[4]) {
      float wet[2] = {pair[0], pair[1]};
      bands_.Process(wet);
      const float mix = fade_[4] * settings_.band_mix;
      for (unsigned c = 0; c < 2; ++c) Blend(pair[c], wet[c], mix);
    }
    if (stage == 1 && fade_[1]) {
      const float gain = 1.f + 31.f * settings_.drive * settings_.drive;
      ProcessGrimeSample(pair, gain, fade_[1] * settings_.drive_mix);
    }
    if (stage == 5) numberz_.Process(pair);
    if (stage == 2 && fade_[2]) {
      ProcessDelaySample(pair, settings_.delay_ms * 44.1f, settings_.feedback, fade_[2] * settings_.delay_mix);
    }
    if (stage == 3 && fade_[3]) {
      const float mix = fade_[3] * reverb_mix_;
      reverb_.ProcessFrames(pair, 1, [mix](float* p, float wet_l, float wet_r) {
        Blend(p[0], wet_l, mix);
        Blend(p[1], wet_r, mix);
      });
    }
  }
  Streams::Meter meter(unsigned channel) const { return streams_.meter(channel); }
 private:
  void ProcessGrimeSample(float* pair, float gain, float mix) {
    if (noise_coefficient_ != noise_target_)
      noise_coefficient_ += .004524887f * (noise_target_ - noise_coefficient_);
    const float old_g = noise_g_;
    if (old_g != noise_g_target_) {
      noise_g_ += .004524887f * (noise_g_target_ - old_g);
      if (noise_g_ != old_g) noise_h_ = 1.f / (1.f + noise_g_ + noise_g_ * noise_g_);
    }
    // Keep both filters warm; a mode edit crossfades over 20ms without
    // resetting either channel, the noise stream or the driven input.
    const float mode_target = float(settings_.noise_filter);
    if (noise_mode_mix_ != mode_target) {
      const float mode_distance = mode_target - noise_mode_mix_;
      noise_mode_mix_ += std::max(-1.f / 882.f, std::min(1.f / 882.f, mode_distance));
    }
    const float g = noise_g_, h = noise_h_, g1 = 1.f + g;
    for (unsigned c = 0; c < 2; ++c) {
      // Independent xorshift streams: no shared upstream global PRNG.
      uint32_t x = random_[c]; x ^= x << 13; x ^= x >> 17; x ^= x << 5;
      random_[c] = x;
      const float white = (float(x >> 8) / 8388608.f - 1.f) * .05f;
      noise_pole_[c][0] += noise_coefficient_ * (white - noise_pole_[c][0]);
      noise_pole_[c][1] += noise_coefficient_ * (noise_pole_[c][0] - noise_pole_[c][1]);
      auto& bp_state = noise_bp_[c];
      const float hp = (white - g1 * bp_state[0] - bp_state[1]) * h;
      const float bp = g * hp + bp_state[0];
      const float lp = g * bp + bp_state[1];
      bp_state[0] = Quiet(g * hp + bp);
      bp_state[1] = Quiet(g * bp + lp);
      float filtered = noise_pole_[c][1];
      Blend(filtered, bp, noise_mode_mix_);
      const float noise = filtered * settings_.noise;
      const float driven = (pair[c] + noise) * gain;
      const float wet = driven / (1.f + std::abs(driven));
      Blend(pair[c], wet, mix);
    }
  }
  void ProcessDelaySample(float* pair, float target, float feedback, float mix) {
    if (delay_frames_ != target) {
      const float distance = target - delay_frames_;
      // Finish below half a sample instead of stalling at float precision.
      delay_frames_ = std::abs(distance) < .5f ? target : delay_frames_ + .001f * distance;
    }
    const unsigned whole = static_cast<unsigned>(delay_frames_);
    const float fraction = delay_frames_ - whole;
    unsigned a = write_ + kDelay - whole;
    if (a >= kDelay) a -= kDelay;
    const unsigned b = a ? (a - 1) : (kDelay - 1);
    for (unsigned c = 0; c < 2; ++c) {
      const float wet = delay_[a][c] + fraction * (delay_[b][c] - delay_[a][c]);
      delay_[write_][c] = Quiet(pair[c] + feedback * wet);
      Blend(pair[c], wet, mix);
    }
    if (++write_ == kDelay) write_ = 0;
  }
  static float NoiseCoefficient(float hz) { return 1.f - std::exp(-6.283185307179586f * hz / 44100.f); }
  static float NoiseG(float hz) { return std::tan(3.14159265358979323846f * hz / 44100.f); }
  static bool Range(float v, float lo, float hi) { return std::isfinite(v) && v >= lo && v <= hi; }
  static bool Unit(float v) { return Range(v, 0.f, 1.f); }
  static float Quiet(float v) { return std::abs(v) < 1e-20f ? 0.f : v; }
  static void Blend(float& dry, float wet, float amount) {
    if (amount == 1.f) dry = wet;
    else if (amount != 0.f) dry += amount * (wet - dry);
  }
  static constexpr unsigned kDelay = 88202;
  PostSettings settings_;
  bool configured_ = false;
  NumberZStage numberz_;
  Streams streams_;
  Bands bands_;
  float fade_[5], delay_frames_;
  float reverb_mix_, reverb_target_, reverb_step_;
  unsigned reverb_ramp_;
  float noise_pole_[2][2], noise_coefficient_, noise_target_;
  float noise_bp_[2][2], noise_g_, noise_g_target_, noise_h_ = 1.f, noise_mode_mix_;
  uint32_t random_[2], write_;
  float delay_[kDelay][2];
  Reverb44k reverb_;
  uint16_t reverb_memory_[32768];
};
}  // namespace gr1
#endif
