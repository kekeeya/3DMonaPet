// Draws the cat as three.js does its unlit materials: the picture's light, turned
// back into what a screen shows by the shader itself, for edges to be smoothed and
// the window blended in what the screen shows. As `cat.hlsl` has it.

#include <metal_stdlib>
using namespace metal;

struct Seen {
    float4x4 clip;
    // What the lids are drawn by (see `core/eyes.rs`).
    float4x4 lid_line_frame;
    float4 lid_plane;
    float4 lid_line;
    float4 lid_line_bend;
    float4 lid_color;
};

struct Corner {
    packed_float3 at;
    packed_float2 uv;
    packed_ushort4 joints;
    packed_float4 weights;
};

struct Drawn {
    float4 at [[position]];
    float2 uv;
    float3 world;
};

// Three rows for each joint: from where a corner is at rest to where it is now.
static float3 moved(constant float4 *joints, uint joint, float4 at) {
    return float3(dot(joints[joint * 3], at), dot(joints[joint * 3 + 1], at), dot(joints[joint * 3 + 2], at));
}

vertex Drawn corner(uint i [[vertex_id]], const device Corner *corners [[buffer(0)]], constant Seen &seen [[buffer(1)]], constant float4 *joints [[buffer(2)]]) {
    const device Corner &c = corners[i];
    float4 at = float4(float3(c.at), 1);
    float3 world = float3(0);
    for (uint j = 0; j < 4; j++) world += moved(joints, c.joints[j], at) * c.weights[j];
    Drawn d;
    d.at = seen.clip * float4(world, 1);
    d.uv = c.uv;
    d.world = world;
    return d;
}

static float3 shown(float3 light) {
    return mix(pow(max(light, 0.0), 0.41666) * 1.055 - 0.055, light * 12.92, step(light, 0.0031308));
}

fragment float4 plain(Drawn d [[stage_in]], texture2d<float> picture [[texture(0)]], sampler how [[sampler(0)]]) {
    return float4(shown(picture.sample(how, d.uv).rgb), 1);
}

fragment float4 lidded(Drawn d [[stage_in]], constant Seen &seen [[buffer(0)]], texture2d<float> picture [[texture(0)]], sampler how [[sampler(0)]]) {
    float3 color = shown(picture.sample(how, d.uv).rgb);
    // Across each eye from its inner edge (-1) to its outer (1): the line tilts up
    // outwards and arches up in the middle.
    float3 q = (seen.lid_line_frame * float4(d.world, 1)).xyz;
    float u = clamp((abs(q.x) - seen.lid_line.x) / seen.lid_line.y, -1.0, 1.0);
    float y = seen.lid_line.z + seen.lid_line_bend.x * u + seen.lid_line_bend.y * (1 - u * u);
    if (abs(q.y - y) < seen.lid_line.w) color = seen.lid_color.rgb;
    if (dot(seen.lid_plane.xyz, d.world) > seen.lid_plane.w) color = seen.lid_color.rgb;
    return float4(color, 1);
}

// The effects: pictures laid over the cat, their colours as far as they show.

struct Mark {
    // Its four corners where the card draws them, and how opaque it is.
    float4 corners[2];
    float4 opacity;
};

struct Marked {
    float4 at [[position]];
    float2 uv;
    float opacity [[flat]];
};

// Corners 0 to 3 are its top left, top right, bottom left and bottom right.
vertex Marked mark(uint i [[vertex_id]], constant Mark &m [[buffer(0)]]) {
    float4 pair = m.corners[i / 2];
    Marked d;
    d.at = float4(i % 2 == 0 ? pair.xy : pair.zw, 0, 1);
    d.uv = float2(i % 2, i / 2);
    d.opacity = m.opacity.x;
    return d;
}

fragment float4 marked(Marked d [[stage_in]], texture2d<float> picture [[texture(0)]], sampler how [[sampler(0)]]) {
    return picture.sample(how, d.uv) * d.opacity;
}
