// libpulse 由创建对象的线程独占。只向 Rust 暴露受限的创建、写入和释放操作。
#include <pulse/pulseaudio.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

typedef struct {
    pa_mainloop *loop;
    pa_context *ctx;
    pa_stream *stream;
    void *queue;
    char sink[64], mic[72], monitor[96], marker[64];
    char default_sink[512], default_source[512];
    uint32_t sink_mod, mic_mod, sink_index, monitor_index, mic_index, cookie;
    int ok, found, failed, changed;
} RvPulse;

extern void rv_pulse_fill(void *, int16_t *, size_t);

static int equal(const char *a, const char *b) { return a && b && !strcmp(a,b); }
static int64_t millis(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC,&t);
    return t.tv_sec*1000 + t.tv_nsec/1000000;
}
static int pump(RvPulse *p) {
    int result=0;
    return pa_mainloop_iterate(p->loop,0,&result)>=0 &&
        PA_CONTEXT_IS_GOOD(pa_context_get_state(p->ctx));
}
static int wait_op(RvPulse *p, pa_operation *op) {
    if (!op) return 0;
    int64_t end=millis()+3000;
    while (pa_operation_get_state(op)==PA_OPERATION_RUNNING && millis()<end && pump(p)) usleep(1000);
    int ok=pa_operation_get_state(op)==PA_OPERATION_DONE;
    if (!ok) pa_operation_cancel(op);
    pa_operation_unref(op);
    return ok;
}

static void server_info(pa_context *ctx,const pa_server_info *i,void *data){
    (void)ctx;
    RvPulse *p=data;
    if (!i) return;
    const char *sink=i->default_sink_name ? i->default_sink_name : "";
    const char *source=i->default_source_name ? i->default_source_name : "";
    if (strlen(sink)>=sizeof p->default_sink || strlen(source)>=sizeof p->default_source) return;
    if (p->changed) {
        p->ok=equal(sink,p->default_sink) && equal(source,p->default_source) && p->cookie==i->cookie;
    } else {
        strcpy(p->default_sink,sink);
        strcpy(p->default_source,source);
        p->cookie=i->cookie;
        p->ok=1;
    }
}
static int defaults(RvPulse *p) {
    p->ok=0;
    return wait_op(p,pa_context_get_server_info(p->ctx,server_info,p)) && p->ok;
}

static void sink_info(pa_context *ctx,const pa_sink_info *i,int end,void *data) {
    (void)ctx;
    RvPulse *p=data;
    if (end || !i) return;
    if (!equal(i->name,p->sink)) return;
    p->found=1;
    if (i->owner_module!=p->sink_mod || i->sample_spec.rate!=48000 || i->sample_spec.channels!=1 ||
        !equal(i->monitor_source_name,p->monitor) ||
        !equal(pa_proplist_gets(i->proplist,"remotevoice.owner"),p->marker)) return;
    p->sink_index=i->index;
    p->monitor_index=i->monitor_source;
    p->ok=1;
}
static void mic_info(pa_context *ctx,const pa_source_info *i,int end,void *data) {
    (void)ctx;
    RvPulse *p=data;
    if (end || !i || !equal(i->name,p->mic)) return;
    p->found=1;
    if (i->owner_module!=p->mic_mod || i->sample_spec.rate!=48000 || i->sample_spec.channels!=1 ||
        !equal(pa_proplist_gets(i->proplist,"remotevoice.owner"),p->marker)) return;
    p->mic_index=i->index;
    p->ok=1;
}
// 只接受当前 remap 模块从本虚拟输出 monitor 取样，不能连接到物理麦克风。
static void upstream(pa_context *ctx,const pa_source_output_info *i,int end,void *data) {
    (void)ctx;
    RvPulse *p=data;
    if (!end && i && i->owner_module==p->mic_mod && i->source==p->monitor_index) p->ok=1;
}
static int inspect(RvPulse *p,int source,int vacant) {
    p->ok=0;
    p->found=0;
    pa_operation *op=source ? pa_context_get_source_info_list(p->ctx,mic_info,p)
                            : pa_context_get_sink_info_list(p->ctx,sink_info,p);
    if (!wait_op(p,op)) return 0;
    return vacant ? !p->found : p->ok;
}
static int valid_pair(RvPulse *p) {
    if (!inspect(p,0,0) || !inspect(p,1,0)) return 0;
    p->ok=0;
    return wait_op(p,pa_context_get_source_output_info_list(p->ctx,upstream,p)) && p->ok;
}
static void loaded(pa_context *ctx,uint32_t index,void *data) {
    (void)ctx;
    *(uint32_t*)data=index;
}
static void succeeded(pa_context *ctx,int ok,void *data){
    (void)ctx;
    ((RvPulse*)data)->ok=ok;
}

static void dispose(RvPulse *p) {
    if (!p) return;
    if (p->stream) {
        pa_stream_set_write_callback(p->stream,NULL,NULL);
        pa_stream_set_moved_callback(p->stream,NULL,NULL);
        if (pa_stream_get_state(p->stream)==PA_STREAM_READY) {
            pa_operation *op=pa_stream_flush(p->stream,NULL,NULL);
            if (op) pa_operation_unref(op);
        }
        pa_stream_disconnect(p->stream);
        pa_stream_unref(p->stream);
    }
    if (p->ctx) {
        pa_context_disconnect(p->ctx);
        pa_context_unref(p->ctx);
    }
    if (p->loop) pa_mainloop_free(p->loop);
    free(p);
}
static RvPulse *connect_local(const char *socket,const char *id,const char *marker){
    if (getuid()==0 || strncmp(socket,"unix:/",6) || strlen(id)!=32 || strlen(marker)!=32 ||
        strspn(id,"0123456789abcdef")!=32 || strspn(marker,"0123456789abcdef")!=32) return NULL;
    RvPulse *p=calloc(1,sizeof *p);
    if (!p) return NULL;
    p->sink_mod=p->mic_mod=PA_INVALID_INDEX;
    snprintf(p->sink,sizeof p->sink,"rv_%s",id);
    snprintf(p->mic,sizeof p->mic,"%s_mic",p->sink);
    snprintf(p->monitor,sizeof p->monitor,"%s.monitor",p->sink);
    strcpy(p->marker,marker);
    p->loop=pa_mainloop_new();
    if (!p->loop) goto fail;
    p->ctx=pa_context_new(pa_mainloop_get_api(p->loop),"Remote Voice");
    if (!p->ctx || pa_context_connect(p->ctx,socket,PA_CONTEXT_NOAUTOSPAWN,NULL)<0) goto fail;
    int64_t end=millis()+3000;
    while (pa_context_get_state(p->ctx)!=PA_CONTEXT_READY) {
        if (millis()>=end || !pump(p)) goto fail;
        usleep(1000);
    }
    if (pa_context_is_local(p->ctx)!=1 || !defaults(p)) goto fail;
    return p;
fail:
    dispose(p);
    return NULL;
}

// 回收前重新核对模块类型及本次创建标记。拒绝使用上次服务连接的数字索引。
static void owned(pa_context *ctx,const pa_module_info *i,int end,void *data) {
    (void)ctx;
    RvPulse *p=data;
    if (end || !i || !i->argument || !strstr(i->argument,p->marker)) return;
    if ((i->index==p->mic_mod && equal(i->name,"module-remap-source") && strstr(i->argument,p->mic)) ||
        (i->index==p->sink_mod && equal(i->name,"module-null-sink") && strstr(i->argument,p->sink))) p->ok=1;
}
static void release_module(RvPulse *p,uint32_t index){
    if (index==PA_INVALID_INDEX || pa_context_get_state(p->ctx)!=PA_CONTEXT_READY) return;
    p->ok=0;
    if (wait_op(p,pa_context_get_module_info(p->ctx,index,owned,p)) && p->ok)
        wait_op(p,pa_context_unload_module(p->ctx,index,NULL,NULL));
}
void rv_mic_release(RvPulse *p){
    if (!p) return;
    release_module(p,p->mic_mod);
    release_module(p,p->sink_mod);
    dispose(p);
}

// 模块或上游变化时只置位，避免在回调中执行递归的主循环。
static void change(pa_context *ctx,pa_subscription_event_type_t t,uint32_t index,void *data){
    (void)ctx;
    RvPulse *p=data;
    int f=t&PA_SUBSCRIPTION_EVENT_FACILITY_MASK;
    if ((f==PA_SUBSCRIPTION_EVENT_SINK && index==p->sink_index) ||
        (f==PA_SUBSCRIPTION_EVENT_SOURCE && index==p->mic_index) ||
        f==PA_SUBSCRIPTION_EVENT_SOURCE_OUTPUT) p->changed=2;
}
RvPulse *rv_mic_create(const char *socket,const char *id,const char *marker,uint32_t proof[4]){
    RvPulse *p=connect_local(socket,id,marker);
    if (!p) return NULL;
    char args[512];
    if (!inspect(p,0,1) || !inspect(p,1,1)) goto fail;
    snprintf(args,sizeof args,"sink_name=%s format=s16le rate=48000 channels=1 channel_map=mono "
        "sink_properties=\"device.description='Remote Voice Output' remotevoice.owner=%s\"",p->sink,marker);
    if (!wait_op(p,pa_context_load_module(p->ctx,"module-null-sink",args,loaded,&p->sink_mod)) ||
        !inspect(p,0,0)) goto fail;
    snprintf(args,sizeof args,"master=%s source_name=%s format=s16le rate=48000 channels=1 channel_map=mono "
        "source_properties=\"device.description='Remote Voice Mic' remotevoice.owner=%s\"",p->monitor,p->mic,marker);
    if (!wait_op(p,pa_context_load_module(p->ctx,"module-remap-source",args,loaded,&p->mic_mod))) goto fail;
    p->changed=1;
    if (!valid_pair(p) || !defaults(p)) goto fail;
    pa_context_set_subscribe_callback(p->ctx,change,p);
    p->ok=0;
    if (!wait_op(p,pa_context_subscribe(p->ctx,PA_SUBSCRIPTION_MASK_SINK|PA_SUBSCRIPTION_MASK_SOURCE|
        PA_SUBSCRIPTION_MASK_SOURCE_OUTPUT,succeeded,p)) || !p->ok) goto fail;
    proof[0]=p->cookie; proof[1]=p->sink_mod; proof[2]=p->mic_mod; proof[3]=p->sink_index;
    return p;
fail:
    rv_mic_release(p);
    return NULL;
}
int rv_mic_poll(RvPulse *p){
    if (!pump(p)) return 0;
    if (p->changed==2) {
        p->changed=1;
        return valid_pair(p);
    }
    return 1;
}

static int correct(RvPulse *p) {
    return !p->failed && pa_stream_get_state(p->stream)==PA_STREAM_READY &&
        pa_stream_get_device_index(p->stream)==p->sink_index &&
        equal(pa_stream_get_device_name(p->stream),p->sink);
}
static void moved(pa_stream *stream,void *data){
    (void)stream;
    ((RvPulse*)data)->failed=1;
}
static void write_audio(pa_stream *stream,size_t bytes,void *data){
    RvPulse *p=data;
    int16_t pcm[960];
    while(bytes>=2) {
        if (!correct(p)) {p->failed=1; return;}
        size_t n=bytes>sizeof pcm ? sizeof pcm : bytes;
        n-=n%2;
        rv_pulse_fill(p->queue,pcm,n/2);
        if (pa_stream_write(stream,pcm,n,NULL,0,PA_SEEK_RELATIVE)<0) {p->failed=1; return;}
        bytes-=n;
    }
}

RvPulse *rv_output_open(const char *socket,const char *id,const char *marker,const uint32_t proof[4],void *queue){
    RvPulse *p=connect_local(socket,id,marker);
    if (!p) return NULL;
    p->sink_mod=proof[1]; p->mic_mod=proof[2];
    if (p->cookie!=proof[0] || !valid_pair(p) || p->sink_index!=proof[3]) goto fail;
    p->queue=queue;
    pa_sample_spec spec={PA_SAMPLE_S16LE,48000,1};
    pa_buffer_attr attr={UINT32_MAX,5760,UINT32_MAX,1920,UINT32_MAX};
    p->stream=pa_stream_new(p->ctx,"Remote Voice",&spec,NULL);
    if (!p->stream) goto fail;
    pa_stream_set_moved_callback(p->stream,moved,p);
    pa_stream_set_write_callback(p->stream,write_audio,p);
    if (pa_stream_connect_playback(p->stream,p->sink,&attr,PA_STREAM_DONT_MOVE,NULL,NULL)<0) goto fail;
    int64_t end=millis()+3000;
    while (pa_stream_get_state(p->stream)!=PA_STREAM_READY) {
        if (!PA_STREAM_IS_GOOD(pa_stream_get_state(p->stream)) || millis()>=end || !pump(p)) goto fail;
        usleep(1000);
    }
    if (!correct(p)) goto fail;
    return p;
fail:
    dispose(p);
    return NULL;
}
int rv_output_pump(RvPulse *p){return pump(p) && correct(p);}
void rv_output_close(RvPulse *p){dispose(p);}
