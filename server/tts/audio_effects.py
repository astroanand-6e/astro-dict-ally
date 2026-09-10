"""Audio DSP Effects for Astro Dict Ally Persona Audio.

Provides character-specific audio post-processing in pure Python:
- Astronaut Radio Effect: NASA Apollo bandpass filter (300Hz-3200Hz), Quindar beeps,
  subtle harmonic saturation, and radio squelch static.
- Yoda Cadence: Deliberate contemplative pauses and tempo pacing.
- Mars Telemetry: High-pass planetary comms filter with telemetry sync pulses.
"""

from __future__ import annotations

import array
import math
import random
import struct
from typing import List, Tuple


def generate_quindar_tone(freq_hz: float, duration_ms: float, sample_rate: int = 24000, amplitude: float = 0.18) -> bytes:
    """Generates a pure sine Quindar beep (Apollo standard: 2525Hz intro, 2475Hz outro)."""
    num_samples = int(sample_rate * (duration_ms / 1000.0))
    samples = []
    # 10ms smooth cosine envelope to avoid clicks
    ramp_len = int(sample_rate * 0.010)
    
    for i in range(num_samples):
        # Windowing
        env = 1.0
        if i < ramp_len:
            env = 0.5 * (1.0 - math.cos(math.pi * i / ramp_len))
        elif i > num_samples - ramp_len:
            env = 0.5 * (1.0 - math.cos(math.pi * (num_samples - i) / ramp_len))
            
        t = i / sample_rate
        val = math.sin(2.0 * math.pi * freq_hz * t) * amplitude * env
        # 16-bit signed integer
        sample_val = int(max(-32767, min(32767, val * 32767)))
        samples.append(sample_val)
        
    return struct.pack(f"<{len(samples)}h", *samples)


def generate_radio_static(duration_ms: float, sample_rate: int = 24000, amplitude: float = 0.04) -> bytes:
    """Generates subtle filtered white noise simulating an open radio channel squelch."""
    num_samples = int(sample_rate * (duration_ms / 1000.0))
    samples = []
    prev = 0.0
    for _ in range(num_samples):
        noise = (random.random() * 2.0 - 1.0) * amplitude
        # Simple low-pass filter on the noise
        prev += 0.25 * (noise - prev)
        sample_val = int(max(-32767, min(32767, prev * 32767)))
        samples.append(sample_val)
    return struct.pack(f"<{len(samples)}h", *samples)


def apply_astronaut_radio_filter(
    pcm_bytes: bytes,
    sample_rate: int = 24000,
    add_quindar_tones: bool = True,
    radio_crackle: bool = True,
) -> bytes:
    """Transforms standard speech into an authentic NASA Apollo / ISS astronaut radio transmission.
    
    Processing chain:
    1. Prepend Intro Quindar Tone (2525 Hz, 180 ms) + 60 ms radio opening squelch.
    2. High-pass filter at 350 Hz (cuts mic boom and room rumble).
    3. Low-pass filter at 3100 Hz (simulates VHF AM radio channel bandwidth).
    4. Soft-clipping saturation (tanh-like analog radio limiter).
    5. Append 80 ms tail squelch + Outro Quindar Tone (2475 Hz, 200 ms).
    """
    if not pcm_bytes:
        return pcm_bytes

    num_samples = len(pcm_bytes) // 2
    raw_samples = list(struct.unpack(f"<{num_samples}h", pcm_bytes))

    # Normalize to -1.0 to 1.0 float
    floats = [s / 32768.0 for s in raw_samples]

    # 1. High-Pass Filter (~350 Hz)
    rc_hp = 1.0 / (2.0 * math.pi * 350.0)
    dt = 1.0 / sample_rate
    alpha_hp = rc_hp / (rc_hp + dt)
    hp_floats = [0.0] * len(floats)
    if floats:
        hp_floats[0] = floats[0]
        for i in range(1, len(floats)):
            hp_floats[i] = alpha_hp * (hp_floats[i - 1] + floats[i] - floats[i - 1])

    # 2. Low-Pass Filter (~3100 Hz)
    rc_lp = 1.0 / (2.0 * math.pi * 3100.0)
    alpha_lp = dt / (rc_lp + dt)
    lp_floats = [0.0] * len(hp_floats)
    if hp_floats:
        lp_floats[0] = hp_floats[0]
        for i in range(1, len(hp_floats)):
            lp_floats[i] = lp_floats[i - 1] + alpha_lp * (hp_floats[i] - lp_floats[i - 1])

    # 3. Soft Saturation & Subtle Radio Noise
    processed = []
    for s in lp_floats:
        # Analog saturation (slight overdrive for radio warmth)
        driven = s * 1.35
        sat = math.tanh(driven)
        # Background faint static
        if radio_crackle:
            sat += (random.random() * 2.0 - 1.0) * 0.015
        int_sample = int(max(-32767, min(32767, sat * 32767)))
        processed.append(int_sample)

    speech_pcm = struct.pack(f"<{len(processed)}h", *processed)

    if not add_quindar_tones:
        return speech_pcm

    # Assemble full transmission:
    # [Intro Quindar 2525Hz] + [Open Squelch] + [Filtered Speech] + [Close Squelch] + [Outro Quindar 2475Hz]
    intro_quindar = generate_quindar_tone(2525.0, 160.0, sample_rate, amplitude=0.14)
    open_squelch = generate_radio_static(50.0, sample_rate, amplitude=0.03)
    close_squelch = generate_radio_static(70.0, sample_rate, amplitude=0.04)
    outro_quindar = generate_quindar_tone(2475.0, 180.0, sample_rate, amplitude=0.14)

    return intro_quindar + open_squelch + speech_pcm + close_squelch + outro_quindar


def apply_yoda_cadence(
    pcm_bytes: bytes,
    sample_rate: int = 24000,
    pause_ms: int = 350,
) -> bytes:
    """Inserts contemplative, slow-paced pauses into Yoda's speech."""
    if not pcm_bytes:
        return pcm_bytes

    intro_pause = bytes(int(sample_rate * (pause_ms / 1000.0) * 2))
    return intro_pause + pcm_bytes


def apply_mars_telemetry_filter(
    pcm_bytes: bytes,
    sample_rate: int = 24000,
) -> bytes:
    """Robotic, planetary comms telemetry effect with sync chirps."""
    if not pcm_bytes:
        return pcm_bytes

    sync_pulse = generate_quindar_tone(1800.0, 80.0, sample_rate, amplitude=0.12)
    silence = bytes(int(sample_rate * 0.04 * 2))

    num_samples = len(pcm_bytes) // 2
    raw_samples = list(struct.unpack(f"<{num_samples}h", pcm_bytes))
    floats = [s / 32768.0 for s in raw_samples]

    mod_freq = 60.0
    processed = []
    for i, s in enumerate(floats):
        t = i / sample_rate
        mod = 1.0 + 0.08 * math.sin(2.0 * math.pi * mod_freq * t)
        out = s * mod
        processed.append(int(max(-32767, min(32767, out * 32767))))

    filtered_pcm = struct.pack(f"<{len(processed)}h", *processed)
    return sync_pulse + silence + filtered_pcm
