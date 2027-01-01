// Draws the cat as three.js does its unlit materials: the picture's light, turned
// back into what a screen shows by the shader itself, for edges to be smoothed and
// the window blended in what the screen shows.

cbuffer Seen : register(b0) {
    column_major float4x4 clip;
    // What the lids are drawn by (see `core/eyes.rs`).
    column_major float4x4 lidLineFrame;
    float4 lidPlane;
    float4 lidLine;
    float2 lidLineBend;
    float2 unused;
    float4 lidColor;
};

cbuffer Bones : register(b1) {
    // Three rows for each joint: from where a corner is at rest to where it is now.
    float4 joints[244 * 3];
};

Texture2D picture : register(t0);
SamplerState smooth : register(s0);

struct Corner {
    float3 at : POSITION;
    float2 uv : TEXCOORD;
    uint4 joints : BLENDINDICES;
    float4 weights : BLENDWEIGHT;
};

struct Drawn {
    float4 at : SV_Position;
    float2 uv : TEXCOORD;
    float3 world : WORLD;
};

float3 moved(uint joint, float4 at) {
    return float3(dot(joints[joint * 3], at), dot(joints[joint * 3 + 1], at), dot(joints[joint * 3 + 2], at));
}

Drawn corner(Corner c) {
    float4 at = float4(c.at, 1);
    float3 world = moved(c.joints.x, at) * c.weights.x + moved(c.joints.y, at) * c.weights.y + moved(c.joints.z, at) * c.weights.z + moved(c.joints.w, at) * c.weights.w;
    Drawn d;
    d.at = mul(clip, float4(world, 1));
    d.uv = c.uv;
    d.world = world;
    return d;
}

float3 shown(float3 light) {
    return lerp(pow(max(light, 0), 0.41666) * 1.055 - 0.055, light * 12.92, step(light, 0.0031308));
}

float4 plain(Drawn d) : SV_Target {
    return float4(shown(picture.Sample(smooth, d.uv).rgb), 1);
}

float4 lidded(Drawn d) : SV_Target {
    float3 color = shown(picture.Sample(smooth, d.uv).rgb);
    // Across each eye from its inner edge (-1) to its outer (1): the line tilts up
    // outwards and arches up in the middle.
    float3 q = mul(lidLineFrame, float4(d.world, 1)).xyz;
    float u = clamp((abs(q.x) - lidLine.x) / lidLine.y, -1, 1);
    float y = lidLine.z + lidLineBend.x * u + lidLineBend.y * (1 - u * u);
    if (abs(q.y - y) < lidLine.w) color = lidColor.rgb;
    if (dot(lidPlane.xyz, d.world) > lidPlane.w) color = lidColor.rgb;
    return float4(color, 1);
}
