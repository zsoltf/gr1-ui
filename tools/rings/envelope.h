// One audio-owned detector. Configuration and sparse route projection are control data.
#ifndef GR1_ENVELOPE_H_
#define GR1_ENVELOPE_H_
struct EnvelopeConfig {
  uint32_t enabled,tap,node,output;
  float attack,release,sensitivity,depths[40];
};
static_assert(sizeof(EnvelopeConfig)==188,"Envelope ABI");
struct EnvelopeFollower {
  float input=0,value=0,attack=0,release=0,gain=1;
  float prior_attack=-1,prior_release=-1,prior_sensitivity=-100;
  uint32_t status=0;
  static bool Valid(const EnvelopeConfig& c) {
    if(c.enabled>1 || c.tap>5 || c.output>2) return false;
    for(float v:c.depths) if(!std::isfinite(v)) return false;
    if(!c.enabled) return true;
    return std::isfinite(c.attack)&&c.attack>=.1f&&c.attack<=500.f &&
      std::isfinite(c.release)&&c.release>=1.f&&c.release<=5000.f &&
      std::isfinite(c.sensitivity)&&c.sensitivity>=-36.f&&c.sensitivity<=36.f;
  }
  void Configure(const EnvelopeConfig& c) {
    if(!c.enabled) {input=value=0;status=0;return;}
    if(c.attack!=prior_attack) {attack=-std::expm1(-1.f/(44.1f*c.attack));prior_attack=c.attack;}
    if(c.release!=prior_release) {release=-std::expm1(-1.f/(44.1f*c.release));prior_release=c.release;}
    if(c.sensitivity!=prior_sensitivity) {gain=std::pow(10.f,c.sensitivity/20.f);prior_sensitivity=c.sensitivity;}
  }
  void Next(float left,float right,uint32_t state) {
    status=state;input=state==1?std::max(std::abs(left),std::abs(right)):0.f;
    const float target=std::min(1.f,input*gain);
    value+=(target-value)*(target>value?attack:release);
    // Avoid a permanent subnormal release tail without changing audible CV.
    if(value<1e-20f) value=0;
  }
};
#endif
