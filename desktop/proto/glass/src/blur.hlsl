// Glass layer, mode (c): Dual Kawase blur at half resolution, then a composite pass that
// crops the window's part of the blurred mirror and saturates it (CSS saturate(160%)).
// One fullscreen triangle per pass; no vertex buffer.

Texture2D src : register(t0);
SamplerState samp : register(s0);

cbuffer Params : register(b0) {
    float2 halfpixel;   // half a texel of the source, times the Kawase offset
    float2 uv_off;      // composite: where the window starts inside the source (uv)
    float2 uv_scale;    // composite: how much of the source the window covers (uv)
    float  sat;         // composite: saturation (1.6 = CSS saturate(160%))
    float  pad;
};

struct VO {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VO vs_main(uint id : SV_VertexID) {
    VO o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}

float4 ps_down(VO i) : SV_Target {
    float2 uv = i.uv;
    float2 hp = halfpixel;
    float4 s = src.Sample(samp, uv) * 4.0;
    s += src.Sample(samp, uv - hp);
    s += src.Sample(samp, uv + hp);
    s += src.Sample(samp, uv + float2(hp.x, -hp.y));
    s += src.Sample(samp, uv - float2(hp.x, -hp.y));
    return s / 8.0;
}

float4 ps_up(VO i) : SV_Target {
    float2 uv = i.uv;
    float2 hp = halfpixel;
    float4 s = src.Sample(samp, uv + float2(-hp.x * 2.0, 0.0));
    s += src.Sample(samp, uv + float2(-hp.x, hp.y)) * 2.0;
    s += src.Sample(samp, uv + float2(0.0, hp.y * 2.0));
    s += src.Sample(samp, uv + float2(hp.x, hp.y)) * 2.0;
    s += src.Sample(samp, uv + float2(hp.x * 2.0, 0.0));
    s += src.Sample(samp, uv + float2(hp.x, -hp.y)) * 2.0;
    s += src.Sample(samp, uv + float2(0.0, -hp.y * 2.0));
    s += src.Sample(samp, uv + float2(-hp.x, -hp.y)) * 2.0;
    return s / 12.0;
}

float4 ps_comp(VO i) : SV_Target {
    float2 uv = uv_off + i.uv * uv_scale;
    float3 c = src.Sample(samp, uv).rgb;
    float l = dot(c, float3(0.213, 0.715, 0.072));
    c = lerp(float3(l, l, l), c, sat);
    return float4(saturate(c), 1.0);
}
