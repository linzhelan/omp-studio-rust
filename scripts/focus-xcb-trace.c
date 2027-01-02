/* Diagnostic-only Linux x86_64 XCB software presentation observer. Use only
 * with an isolated synthetic GUI profile. Logs timestamp/rectangle metadata,
 * never reads pixel data, and forwards original arguments unchanged.
 * This is not a production app dependency or GPU-general frame counter. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <fcntl.h>
#include <unistd.h>
#include <time.h>
#include <stdatomic.h>
typedef struct { unsigned int sequence; } cookie_t;
static int logfd = -1;
static void record(const char *name, uint16_t width, uint16_t height, int16_t x, int16_t y) {
    if (logfd < 0) return;
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC,&t)) return;
    char buf[128];
    int n=snprintf(buf,sizeof(buf),"%lld.%09ld %s %u %u %d %d\n",(long long)t.tv_sec,t.tv_nsec,name,width,height,x,y);
    if (n>0 && n<(int)sizeof(buf)) (void)write(logfd,buf,n);
}
__attribute__((constructor)) static void init(void) {
    const char *path=getenv("FOCUS_TRACE_PATH");
    if(path) logfd=open(path,O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC,0600);
}
cookie_t xcb_put_image(void *c,uint8_t format,uint32_t drawable,uint32_t gc,uint16_t width,uint16_t height,int16_t x,int16_t y,uint8_t pad,uint8_t depth,uint32_t len,const uint8_t *data) {
    typedef cookie_t (*fn_t)(void*,uint8_t,uint32_t,uint32_t,uint16_t,uint16_t,int16_t,int16_t,uint8_t,uint8_t,uint32_t,const uint8_t*);
    fn_t f=(fn_t)dlsym(RTLD_NEXT,"xcb_put_image"); if (!f) {void *h=dlopen("libxcb.so.1",RTLD_LAZY|RTLD_NOLOAD);if(h) f=(fn_t)dlsym(h,"xcb_put_image");} if (!f) abort();
    record("put_image",width,height,x,y);
    return f(c,format,drawable,gc,width,height,x,y,pad,depth,len,data);
}
cookie_t xcb_present_pixmap(void *c,uint32_t window,uint32_t pixmap,uint32_t serial,uint32_t valid,uint32_t update,int16_t x,int16_t y,uint32_t crtc,uint32_t wait,uint32_t idle,uint32_t options,uint64_t target,uint64_t divisor,uint64_t rem,uint32_t n,const void *notifies) {
    typedef cookie_t (*fn_t)(void*,uint32_t,uint32_t,uint32_t,uint32_t,uint32_t,int16_t,int16_t,uint32_t,uint32_t,uint32_t,uint32_t,uint64_t,uint64_t,uint64_t,uint32_t,const void*);
    fn_t f=(fn_t)dlsym(RTLD_NEXT,"xcb_present_pixmap"); if (!f) {void *h=dlopen("libxcb-present.so.0",RTLD_LAZY|RTLD_NOLOAD);if(h) f=(fn_t)dlsym(h,"xcb_present_pixmap");} if(!f) abort();
    record("present_pixmap",0,0,x,y);
    return f(c,window,pixmap,serial,valid,update,x,y,crtc,wait,idle,options,target,divisor,rem,n,notifies);
}
