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
#include <memory>
#include "bands.h"
#include "rings/dsp/fx/reverb.h"

namespace gr1 {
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
    fade_=0.f; return true;
  }
  bool Configure(const PostSettings& s) {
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
    settings_=s; return true;
  }
  void Begin() {
      if (settings_.numberz_program != numberz_program_ && fade_ == 0.f &&
          LoadNumberz(settings_.numberz_program))
        numberz_->Pots(settings_.numberz_pots[0], settings_.numberz_pots[1], settings_.numberz_pots[2]);
      if (numberz_ramp_) {
        numberz_mix_ = --numberz_ramp_ ? numberz_mix_ + numberz_step_ : numberz_target_;
      }
    const float target=(settings_.numberz_program!=numberz_program_ || numberz_warm_)?0.f:float((settings_.enabled>>5)&1);
    constexpr float step=1.f/(44100.f*.005f);
    fade_+=std::max(-step,std::min(step,target-fade_));
  }
  void Process(float* pair) {
      if ((fade_ || (numberz_warm_ && (settings_.enabled & 32)))) {
        float wet[2];
        numberz_->Process(pair, wet, 1, numberz_mix_);
        if (numberz_warm_) --numberz_warm_;
        for (unsigned c = 0; c < 2; ++c) Blend(pair[c], wet[c], fade_);
      }
  }
  bool active() const {return (settings_.enabled & 32) || fade_;}
 private:
  bool LoadNumberz(unsigned program) {
    if (!numberz_->Load(gr1_numberz::kPrograms[program], 512)) return false;
    numberz_program_ = program;
    // Fill the new converter's aligned dry/wet path while fully bypassed.
    numberz_warm_ = gr1_numberz::Processor::kLatency;
    return true;
  }
  static void Blend(float& dry,float wet,float amount) {if(amount==1.f) dry=wet;else if(amount!=0.f) dry+=amount*(wet-dry);}
  PostSettings settings_;
  float fade_;
  std::unique_ptr<gr1_numberz::Processor> numberz_;
  float numberz_mix_, numberz_target_, numberz_step_;
  unsigned numberz_ramp_;
  unsigned numberz_program_, numberz_warm_;
};

class PostFx {
 public:
  bool Init() {
    if(!numberz_.Init()) return false;
    streams_.Init();
    bands_.Init();
    std::memset(delay_, 0, sizeof(delay_));
    std::memset(reverb_memory_, 0, sizeof(reverb_memory_));
    std::memset(&reverb_, 0, sizeof(reverb_));
    reverb_.Init(reverb_memory_);
    reverb_.set_amount(1.f);
    reverb_.set_input_gain(.2f);
    reverb_.set_diffusion(.625f);
    up_.Init(44100, 48000, 32);
    down_.Init(48000, 44100, 32. * 48000 / 44100);
    std::memset(wet_, 0, sizeof(wet_));
    frames_ = produced_ = write_ = 0;
    std::fill(fade_, fade_ + 5, 0.f);
    delay_frames_ = settings_.delay_ms * 44.1f;
    reverb_mix_ = reverb_target_ = settings_.reverb_mix;
    reverb_step_ = 0.f; reverb_ramp_ = 0;
    std::memset(noise_pole_, 0, sizeof(noise_pole_));
    noise_coefficient_ = noise_target_ = NoiseCoefficient(settings_.noise_hz);
    std::memset(noise_bp_, 0, sizeof(noise_bp_));
    noise_g_ = noise_g_target_ = NoiseG(settings_.noise_hz);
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
    if (!Valid(s)) return false;
    if(!numberz_.Configure(s)) return false;
    if (s.noise_hz != settings_.noise_hz) {
      noise_target_ = NoiseCoefficient(s.noise_hz);
      noise_g_target_ = NoiseG(s.noise_hz);
    }
    if (s.reverb_mix != settings_.reverb_mix) {
      reverb_target_ = s.reverb_mix;
      reverb_ramp_ = 882;  // 20ms at the host's 44.1kHz, independent of blocks.
      reverb_step_ = (reverb_target_ - reverb_mix_) / float(reverb_ramp_);
    }
    settings_ = s;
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
    // Damping increases high-frequency loss, retaining the upstream LP range.
    reverb_.set_lp(.95f - .9f * s.damping);
    return true;
  }
  bool active() const {
    return settings_.enabled || fade_[0] || fade_[1] || fade_[2] || fade_[3] || fade_[4] || numberz_.active();
  }
  // Normalized interleaved stereo, any partition. Zero/all-off is bit-exact.
  // All storage/tables exist before audio; no allocation, I/O or locks.
  // Only an explicit program change resets NumberZ, at zero stage gain.
  void Process(float* audio, size_t frames, uint32_t gates = 0, const uint32_t* excite_masks = nullptr) {
    if (!active()) return;
    for (size_t n = 0; n < frames; ++n) {
      Begin();
      for (unsigned stage : {0u, 4u, 1u, 5u, 2u, 3u})
        Stage(audio + n * 2, stage, gates, excite_masks);
    }
  }
  void Begin() {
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
        for (unsigned c = 0; c < 2; ++c) Blend(pair[c], wet[c], fade_[4] * settings_.band_mix);
      }
      if (stage == 1 && fade_[1]) {
        noise_coefficient_ += .004524887f * (noise_target_ - noise_coefficient_);
        noise_g_ += .004524887f * (noise_g_target_ - noise_g_);
        // Keep both filters warm; a mode edit crossfades over20ms without
        // resetting either channel, the noise stream or the driven input.
        const float mode_distance = float(settings_.noise_filter) - noise_mode_mix_;
        noise_mode_mix_ += std::max(-1.f / 882.f, std::min(1.f / 882.f, mode_distance));
        const float g = noise_g_, h = 1.f / (1.f + g + g * g);
        const float gain = 1.f + 31.f * settings_.drive * settings_.drive;
        for (unsigned c = 0; c < 2; ++c) {
          // Independent xorshift streams: no shared upstream global PRNG.
          uint32_t x = random_[c]; x ^= x << 13; x ^= x >> 17; x ^= x << 5;
          random_[c] = x;
          const float white = (float(x >> 8) / 8388608.f - 1.f) * .05f;
          noise_pole_[c][0] += noise_coefficient_ * (white - noise_pole_[c][0]);
          noise_pole_[c][1] += noise_coefficient_ * (noise_pole_[c][0] - noise_pole_[c][1]);
          auto& bp_state = noise_bp_[c];
          const float hp = (white - (1.f + g) * bp_state[0] - bp_state[1]) * h;
          const float bp = g * hp + bp_state[0];
          const float lp = g * bp + bp_state[1];
          bp_state[0] = Quiet(g * hp + bp);
          bp_state[1] = Quiet(g * bp + lp);
          float filtered = noise_pole_[c][1];
          Blend(filtered, bp, noise_mode_mix_);
          const float noise = filtered * settings_.noise;
          const float driven = (pair[c] + noise) * gain;
          const float wet = driven / (1.f + std::abs(driven));
          Blend(pair[c], wet, fade_[1] * settings_.drive_mix);
        }
      }
      if(stage==5) numberz_.Process(pair);
      if (stage == 2 && fade_[2]) {
        const float target = settings_.delay_ms * 44.1f;
        const float distance = target - delay_frames_;
        // Finish below half a sample instead of stalling at float precision.
        delay_frames_ = std::abs(distance) < .5f ? target : delay_frames_ + .001f * distance;
        const unsigned whole = static_cast<unsigned>(delay_frames_);
        const float fraction = delay_frames_ - whole;
        const unsigned a = (write_ + kDelay - whole) % kDelay;
        const unsigned b = (a + kDelay - 1) % kDelay;
        for (unsigned c = 0; c < 2; ++c) {
          const float wet = delay_[a][c] + fraction * (delay_[b][c] - delay_[a][c]);
          delay_[write_][c] = Quiet(pair[c] + settings_.feedback * wet);
          Blend(pair[c], wet, fade_[2] * settings_.delay_mix);
        }
        write_ = (write_ + 1) % kDelay;
      }
      if (stage == 3 && fade_[3]) {
        // The unmodified reverb always runs at its original 48kHz clock.
        up_.Push(pair, [&](const float* in) {
          float l = in[0], r = in[1];
          reverb_.Process(&l, &r, 1);
          const float out[2] = {l, r};
          down_.Push(out, [&](const float* host) {
            wet_[produced_ % 256] = {host[0], host[1]}; ++produced_;
          });
        });
        gr1_rings::Stereo wet{};
        if (frames_ >= 64 && frames_ - 64 < produced_)
          wet = wet_[(frames_ - 64) % 256];
        ++frames_;
        Blend(pair[0], wet.l, fade_[3] * reverb_mix_);
        Blend(pair[1], wet.r, fade_[3] * reverb_mix_);
      }
  }
  Streams::Meter meter(unsigned channel) const { return streams_.meter(channel); }
 private:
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
  NumberZStage numberz_;
  Streams streams_;
  Bands bands_;
  float fade_[5], delay_frames_;
  float reverb_mix_, reverb_target_, reverb_step_;
  unsigned reverb_ramp_;
  float noise_pole_[2][2], noise_coefficient_, noise_target_;
  float noise_bp_[2][2], noise_g_, noise_g_target_, noise_mode_mix_;
  uint32_t random_[2], write_;
  float delay_[kDelay][2];
  rings::Reverb reverb_;
  uint16_t reverb_memory_[32768];
  gr1_rings::Converter<2> up_, down_;
  gr1_rings::Stereo wet_[256];
  uint64_t frames_, produced_;
};
}  // namespace gr1
#endif
