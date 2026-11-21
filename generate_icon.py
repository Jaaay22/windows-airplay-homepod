import struct
import zlib
import math

def create_png(width, height, draw_func):
    """Generate a valid 32-bit RGBA PNG image."""
    raw_rows = []
    for y in range(height):
        row = [0] # Filter type 0 (None)
        for x in range(width):
            r, g, b, a = draw_func(x, y, width, height)
            row.extend([int(r), int(g), int(b), int(a)])
        raw_rows.append(bytes(row))
    
    raw_data = b"".join(raw_rows)
    compressed = zlib.compress(raw_data, 9)
    
    def chunk(tag, data):
        length = struct.pack(">I", len(data))
        crc = struct.pack(">I", zlib.crc32(tag + data) & 0xffffffff)
        return length + tag + data + crc

    png = b"\x89PNG\r\n\x1a\n"
    # IHDR: width(4), height(4), bit_depth(1)=8, color_type(1)=6(RGBA), comp(1)=0, filter(1)=0, interlace(1)=0
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    png += chunk(b"IHDR", ihdr)
    png += chunk(b"IDAT", compressed)
    png += chunk(b"IEND", b"")
    return png

def draw_homepod_icon(x, y, w, h):
    # Normalized coords (-1.0 to 1.0)
    nx = (x - w / 2.0) / (w / 2.0)
    ny = (y - h / 2.0) / (h / 2.0)
    
    # Outer rounded square background (Superellipse/Squircle)
    # squircle equation: (x/r)^4 + (y/r)^4 <= 1
    r_sq = 0.88
    dist_sq = (abs(nx) / r_sq)**4 + (abs(ny) / r_sq)**4
    
    if dist_sq > 1.05:
        return (0, 0, 0, 0) # Transparent
    
    # Antialiased border
    alpha_bg = 255
    if dist_sq > 0.95:
        edge = (1.05 - dist_sq) / 0.10
        alpha_bg = int(max(0, min(255, edge * 255)))

    # Gradient teal background: from #0d9488 (top) to #042f2e / #0f766e (bottom)
    t = (ny + 1.0) / 2.0
    bg_r = int(13 * (1 - t) + 15 * t)
    bg_g = int(184 * (1 - t) + 118 * t)
    bg_b = int(166 * (1 - t) + 110 * t)

    # HomePod Speaker silhouette in center (rounded vertical pill)
    # Speaker body: width ~ 0.50, height ~ 0.60
    spk_w = 0.44
    spk_h = 0.54
    # Squircle for speaker
    d_spk = (abs(nx) / spk_w)**3.2 + (abs(ny + 0.05) / spk_h)**3.2

    # Draw AirPlay sound waves / concentric rings above speaker or on body
    # Center ring:
    dist_center = math.sqrt(nx*nx + (ny + 0.05)**2)

    # Inside speaker body:
    if d_spk <= 1.0:
        # Speaker mesh dark slate color #1e293b with touch screen glass at top
        if ny < -0.32: # Top touch surface
            # Glossy white touch ring
            ring_d = math.sqrt((nx / 0.28)**2 + ((ny + 0.35) / 0.12)**2)
            if 0.6 <= ring_d <= 0.9:
                return (255, 255, 255, alpha_bg)
            elif ring_d < 0.6:
                # Siri multicolored glow hint
                return (240, 245, 255, alpha_bg)
            else:
                return (40, 48, 60, alpha_bg)
        
        # Audio wave symbol in the center of speaker body
        # 3 AirPlay concentric arcs
        wave_y = ny + 0.05
        wave_dist = math.sqrt(nx*nx + wave_y*wave_y)
        
        # Small central speaker dot
        if wave_dist < 0.07:
            return (255, 255, 255, alpha_bg)
        
        # Arc 1
        if 0.13 <= wave_dist <= 0.18 and abs(nx) <= wave_dist * 0.9:
            return (255, 255, 255, alpha_bg)
        
        # Arc 2
        if 0.24 <= wave_dist <= 0.29 and abs(nx) <= wave_dist * 0.9:
            return (255, 255, 255, alpha_bg)

        # Speaker dark body
        return (24, 30, 42, alpha_bg)

    # Outer sound wave ripples radiating outward from speaker
    # Ripple 1
    if 0.60 <= dist_center <= 0.66:
        wave_alpha = int(alpha_bg * 0.45)
        return (255, 255, 255, wave_alpha)
    # Ripple 2
    if 0.74 <= dist_center <= 0.79:
        wave_alpha = int(alpha_bg * 0.25)
        return (255, 255, 255, wave_alpha)

    return (bg_r, bg_g, bg_b, alpha_bg)

def build_ico(sizes, output_path):
    png_images = []
    for s in sizes:
        png_data = create_png(s, s, draw_homepod_icon)
        png_images.append((s, png_data))
    
    # Build ICO
    count = len(png_images)
    header = struct.pack("<HHH", 0, 1, count)
    
    # 6 bytes header + 16 bytes per entry
    offset = 6 + 16 * count
    entries = []
    
    for s, data in png_images:
        w_byte = 0 if s == 256 else s
        h_byte = 0 if s == 256 else s
        entry = struct.pack(
            "<BBBBHHII",
            w_byte,        # Width
            h_byte,        # Height
            0,             # Color count
            0,             # Reserved
            1,             # Color planes
            32,            # Bits per pixel
            len(data),     # Size of image data
            offset         # Offset
        )
        entries.append(entry)
        offset += len(data)
    
    with open(output_path, "wb") as f:
        f.write(header)
        for e in entries:
            f.write(e)
        for _, data in png_images:
            f.write(data)
    print(f"Generated {output_path} with sizes: {sizes}")

if __name__ == "__main__":
    sizes = [16, 32, 48, 64, 128, 256]
    build_ico(sizes, "/Users/derickfeng/.gemini/antigravity/scratch/windows-airplay-homepod/crates/homepod-cast/icon.ico")
