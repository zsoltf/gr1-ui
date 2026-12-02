// Differential public-core checks; never loads the GR-1 synthesis engine.
#include <fv1/fv1.h>
#include <algorithm>
#include <array>
#include <bit>
#include <cassert>
#include <cfenv>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <limits>
#pragma STDC FENV_ACCESS ON

struct Core {
  void* library;
  fv1_engine* engine;
  decltype(&fv1_create) create;
  decltype(&fv1_destroy) destroy;
  decltype(&fv1_load_words) load;
  decltype(&fv1_set_pots) pots;
  decltype(&fv1_process_sample) sample;
  decltype(&fv1_get_snapshot) snapshot;
  decltype(&fv1_get_state_digest) digest;
  decltype(&fv1_read_delay_word) read;
  decltype(&fv1_reset) reset;
  decltype(&fv1_debug_begin_sample) begin;
  decltype(&fv1_debug_step_instruction) step;
  decltype(&fv1_debug_finish_sample) finish;
  int (*native_id)(const fv1_engine*);
  uint64_t (*native_samples)(const fv1_engine*);
  template<class T> T Symbol(const char* name) {
    auto p=dlsym(library,name);
    if(!p) std::fprintf(stderr,"Missing %s: %s\n",name,dlerror());
    assert(p);return reinterpret_cast<T>(p);
  }
  Core(const char* path,fv1_delay_model model):engine(nullptr) {
    library=dlopen(path,RTLD_LOCAL|RTLD_NOW);
    if(!library) std::fprintf(stderr,"Cannot load %s: %s\n",path,dlerror());
    assert(library);
#define LOAD(field, name) field=Symbol<decltype(field)>(name)
    LOAD(create,"fv1_create");LOAD(destroy,"fv1_destroy");LOAD(load,"fv1_load_words");
    LOAD(pots,"fv1_set_pots");LOAD(sample,"fv1_process_sample");LOAD(snapshot,"fv1_get_snapshot");
    LOAD(digest,"fv1_get_state_digest");LOAD(read,"fv1_read_delay_word");LOAD(reset,"fv1_reset");
    LOAD(begin,"fv1_debug_begin_sample");LOAD(step,"fv1_debug_step_instruction");LOAD(finish,"fv1_debug_finish_sample");
#undef LOAD
    native_id=reinterpret_cast<decltype(native_id)>(dlsym(library,"fv1_test_native_program"));
    native_samples=reinterpret_cast<decltype(native_samples)>(dlsym(library,"fv1_test_native_samples"));
    fv1_config cfg{32768.,model};engine=create(&cfg);assert(engine);
  }
  ~Core() {destroy(engine);dlclose(library);}
};

static void EqualState(Core& a,Core& b) {
  fv1_snapshot x{},y{};a.snapshot(a.engine,&x);b.snapshot(b.engine,&y);
  assert(!std::memcmp(&x,&y,sizeof(x)));
}
static void EqualDigest(Core& a,Core& b) {
  fv1_state_digest x{},y{};assert(!a.digest(a.engine,&x) && !b.digest(b.engine,&y));
  assert(!std::memcmp(&x,&y,sizeof(x)));
}
static void EqualDelay(Core& a,Core& b) {
  for(uint32_t address=0;address<FV1_DELAY_WORDS;++address) {
    int32_t x,y;assert(!a.read(a.engine,address,&x) && !b.read(b.engine,address,&y));assert(x==y);
  }
}
static void Sample(Core& a,Core& b,float input) {
  float l[2],r[2];assert(!a.sample(a.engine,input,-input,&l[0],&r[0]));
  assert(!b.sample(b.engine,input,-input,&l[1],&r[1]));
  assert(std::bit_cast<uint32_t>(l[0])==std::bit_cast<uint32_t>(l[1]));
  assert(std::bit_cast<uint32_t>(r[0])==std::bit_cast<uint32_t>(r[1]));EqualState(a,b);
}
static void SetFZ(bool enabled) {
#if defined(__aarch64__)
  uint64_t control;asm volatile("mrs %0, fpcr":"=r"(control));
  control=(control&~(1ull<<24))|(uint64_t(enabled)<<24);
  asm volatile("msr fpcr, %0"::"r"(control):"memory");
  asm volatile("mrs %0, fpcr":"=r"(control));assert(bool(control&(1ull<<24))==enabled);
#elif defined(__arm__)
  uint32_t control;asm volatile("vmrs %0, fpscr":"=r"(control));
  control=(control&~(1u<<24))|(uint32_t(enabled)<<24);
  asm volatile("vmsr fpscr, %0"::"r"(control):"memory");
  asm volatile("vmrs %0, fpscr":"=r"(control));assert(bool(control&(1u<<24))==enabled);
#else
  if(enabled) {std::fprintf(stderr,"FZ control unsupported on this build\n");std::abort();}
#endif
  // Verify arithmetic observes the control, not only the control-register bit.
  volatile float tiny=std::bit_cast<float>(uint32_t(1)),scale=2.f;
  const float result=tiny*scale;
  assert(std::bit_cast<uint32_t>(result)==(enabled?0u:2u));
  std::printf("PASS FZ=%d arithmetic witness bits=%u\n",enabled,std::bit_cast<uint32_t>(result));
}
static void Debug(Core& a,Core& b) {
  auto before=b.native_samples(b.engine);
  assert(!a.begin(a.engine,.8f,-.9f) && !b.begin(b.engine,.8f,-.9f));
  float l[2],r[2];assert(a.sample(a.engine,0,0,l,r)==FV1_ERROR_BAD_STATE);
  assert(b.sample(b.engine,0,0,l,r)==FV1_ERROR_BAD_STATE);
  for(unsigned i=0;i<128;++i) {
    fv1_trace x{},y{};assert(!a.step(a.engine,&x) && !b.step(b.engine,&y));
    assert(!std::memcmp(&x,&y,sizeof(x)));if(x.sample_finished) break;
  }
  assert(!a.finish(a.engine,&l[0],&r[0]) && !b.finish(b.engine,&l[1],&r[1]));
  assert(!std::memcmp(&l[0],&l[1],sizeof(float)) && !std::memcmp(&r[0],&r[1],sizeof(float)));
  assert(b.native_samples(b.engine)==before);EqualState(a,b);EqualDigest(a,b);
}
int main(int argc,char** argv) {
  if((argc!=4 && argc!=5) || (argc==5 && std::strcmp(argv[4],"--ftz"))) {
    std::fprintf(stderr,"usage: core-conformance REFERENCE TRACE_CORE PROGRAMS_BIN [--ftz]\n");return 2;
  }
  const bool fz=argc==5;SetFZ(fz);
  auto file=std::fopen(argv[3],"rb");assert(file);
  std::array<std::array<uint32_t,128>,53> programs{};
  for(auto& words:programs) {unsigned char bytes[512];assert(std::fread(bytes,1,512,file)==512);
    for(unsigned i=0;i<128;++i) {auto p=bytes+i*4;words[i]=(uint32_t(p[0])<<24)|(uint32_t(p[1])<<16)|(uint32_t(p[2])<<8)|p[3];}}
  assert(std::fgetc(file)==EOF);std::fclose(file);
  for(auto model:{FV1_DELAY_REFERENCE_16,FV1_DELAY_FULL_24}) {
    Core a(argv[1],model),b(argv[2],model);
    assert(!a.native_id && b.native_id && b.native_samples);
    for(unsigned program=0;program<programs.size();++program) {
      auto words=programs[program];
      for(auto c:{&a,&b}) assert(!c->load(c->engine,words.data(),128));
      assert(b.native_id(b.engine)==int(program));auto before=b.native_samples(b.engine);
      for(auto pot:{0.f,1.f,.37f}) {for(auto c:{&a,&b}) c->pots(c->engine,pot,.61f,.83f);
        for(unsigned i=0;i<256;++i) Sample(a,b,float(int(i%31)-15)/16.f);}
      assert(b.native_samples(b.engine)==before+768);EqualDigest(a,b);
      if(program==2 || program==24 || program==32) EqualDelay(a,b);
      Debug(a,b);
      for(int clear:{0,1}) {
        a.reset(a.engine,clear);b.reset(b.engine,clear);assert(b.native_id(b.engine)==int(program));
        before=b.native_samples(b.engine);Sample(a,b,.1f);assert(b.native_samples(b.engine)==before+1);EqualDigest(a,b);
      }
      // Legal one-word changes must use the interpreter, then select native again.
      for(unsigned address:{0u,63u,127u}) {
        auto changed=words;changed[address]^=1u<<20;
        for(auto c:{&a,&b}) assert(!c->load(c->engine,changed.data(),128));
        assert(b.native_id(b.engine)==-1);before=b.native_samples(b.engine);
        for(unsigned i=0;i<16;++i) Sample(a,b,float(i)/16.f);
        assert(b.native_samples(b.engine)==before);EqualDigest(a,b);
        for(auto c:{&a,&b}) assert(!c->load(c->engine,words.data(),128));
        assert(b.native_id(b.engine)==int(program));
      }
      if(model==FV1_DELAY_REFERENCE_16) {
        const int modes[]={FE_TONEAREST,FE_UPWARD,FE_DOWNWARD,FE_TOWARDZERO};
        const float tiny=std::numeric_limits<float>::denorm_min();
        const float inputs[]={tiny,-tiny,0.f,-0.f,0x1p-24f,-0x1p-24f,1.f,-1.f,1.1f,-1.1f,INFINITY,-INFINITY,NAN,.37f};
        unsigned checked=0,changed_modes=0;before=b.native_samples(b.engine);
        for(unsigned k=0;k<511;++k) {assert(!fesetround(FE_TONEAREST));float mid=float((k+.5)/511.);
          for(float pot:{std::nextafter(mid,0.f),mid,std::nextafter(mid,1.f),tiny}) {
            for(auto c:{&a,&b}) c->pots(c->engine,pot,mid,tiny);int nearest=-1;
            for(int mode:modes) {assert(!fesetround(mode));float in=inputs[checked%std::size(inputs)],l[2],r[2];int flags[2];Core* c[]={&a,&b};
              for(unsigned n=0;n<2;++n) {assert(!feclearexcept(FE_ALL_EXCEPT));assert(!c[n]->sample(c[n]->engine,in,-in,&l[n],&r[n]));flags[n]=fetestexcept(FE_ALL_EXCEPT);}
              if(flags[0]!=flags[1] || std::memcmp(&l[0],&l[1],sizeof(float)) || std::memcmp(&r[0],&r[1],sizeof(float))) {
                std::fprintf(stderr,"Fenv mismatch model=%d program=%u k=%u mode=%d FZ=%d flags=%d/%d\n",model,program,k,mode,fz,flags[0],flags[1]);return 3;
              }
              EqualState(a,b);fv1_snapshot state{};a.snapshot(a.engine,&state);
              if(mode==FE_TONEAREST) nearest=state.regs[FV1_REG_POT0];else changed_modes+=nearest!=state.regs[FV1_REG_POT0];++checked;
            }
          }
        }
        assert(changed_modes && b.native_samples(b.engine)==before+checked);EqualDigest(a,b);
        std::printf("PASS model=%d program=%u FZ=%d native=fenv %u samples, PCM/state/flags, %u changed-rounding witnesses\n",model,program,fz,checked,changed_modes);
      }
      assert(!fesetround(FE_TONEAREST));
      auto invalid=words;invalid[0]=(0x14u<<5)|5;invalid[64]=21+program%11;
      assert(a.load(a.engine,invalid.data(),128)==FV1_ERROR_INVALID_PROGRAM);
      assert(b.load(b.engine,invalid.data(),128)==FV1_ERROR_INVALID_PROGRAM);
      assert(b.native_id(b.engine)==-1);before=b.native_samples(b.engine);
      Debug(a,b);Sample(a,b,.25f);assert(b.native_samples(b.engine)==before);EqualDigest(a,b);
      for(auto c:{&a,&b})assert(!c->load(c->engine,words.data(),128));
      assert(b.native_id(b.engine)==int(program));
    }
    // Independent signed RAM pattern through wrap, partial rejection and reset.
    std::array<uint32_t,128> words{};words.fill(17);words[0]=(0x14u<<5)|5;words[1]=2;
    for(auto c:{&a,&b}) assert(!c->load(c->engine,words.data(),128));
    const int32_t pattern[]={-8388608,-257,-256,-255,-1,0,1,255,256,257,8388607};
    constexpr unsigned length=32768+137;
    for(unsigned i=0;i<length;++i) Sample(a,b,float(pattern[i%std::size(pattern)])/8388608.f);
    for(unsigned opcode=21;opcode<=31;++opcode) {
      auto invalid=words;invalid[2]=opcode;
      assert(a.load(a.engine,invalid.data(),128)==FV1_ERROR_INVALID_PROGRAM);
      assert(b.load(b.engine,invalid.data(),128)==FV1_ERROR_INVALID_PROGRAM);
      assert(b.native_id(b.engine)==-1);EqualState(a,b);
    }
    for(int clear:{0,1}) {a.reset(a.engine,clear);b.reset(b.engine,clear);
      for(unsigned address=0;address<32768;++address) {
        unsigned tick=(0u-address)&32767;if(tick+32768<length) tick+=32768;
        int32_t expected=clear?0:pattern[tick%std::size(pattern)];if(model==FV1_DELAY_REFERENCE_16) expected&=~255;
        for(auto c:{&a,&b}) {int32_t actual;assert(!c->read(c->engine,address,&actual));assert(actual==expected);}
      }
      Debug(a,b);Sample(a,b,.25f);EqualDigest(a,b);
    }
    std::printf("PASS model=%d FZ=%d all53 native IDs/audio/debug/reset,159 changed-image fallbacks, full signed RAM and invalid21-31\n",model,fz);std::fflush(stdout);
  }
}
