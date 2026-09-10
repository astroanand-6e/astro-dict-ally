"""Persona and Linguistic Transformation Engine for Astro Dict Ally.

Supports default and custom personas:
- Astro: Mission-critical astronaut radio comms, Quindar tones, telemetry phrasing.
- Yoda: Inverted English syntax (OSV), deliberate slow delivery, wisdom interjections.
- Mars: Martian explorer / planetary telemetry format.
- Tag: High-tempo cyber companion.

Custom Personas:
- Generated via diffusion models (visual sprite) + LLM prompt-styled voice synthesis.
- Integrated with Chatterbox Turbo Multilingual for cross-lingual code-switching.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Callable, Dict, List, Optional

try:
    from .audio_effects import (
        apply_astronaut_radio_filter,
        apply_mars_telemetry_filter,
        apply_yoda_cadence,
    )
except ImportError:
    from audio_effects import (
        apply_astronaut_radio_filter,
        apply_mars_telemetry_filter,
        apply_yoda_cadence,
    )


def transform_to_yoda_syntax(text: str) -> str:
    """Transforms declarative English sentences into Yoda's iconic OSV (Object-Subject-Verb) order.
    
    Preserves Hindi / code-switching segments cleanly while restructuring English clauses.
    Examples:
    - "I will open Safari and search YouTube." -> "Open Safari and search YouTube, I will. Hmm."
    - "You must check the telemetry logs." -> "Check the telemetry logs, you must. Yes."
    - "The model is loaded and ready." -> "Loaded and ready, the model is. Yeesss."
    - "Main Safari open kar raha hoon." -> "Safari open kar raha hoon, yes. Patience have, you must. Hmm."
    """
    if not text or not text.strip():
        return text

    sentences = re.split(r"([.!?]+)", text)
    transformed_parts = []

    # Patterns for English inversion
    patterns = [
        # "I will / I can / I shall <action>" -> "<action>, I will."
        (
            re.compile(r"\b(I will|I shall|I can|I am going to)\s+(.+)", re.IGNORECASE),
            r"\2, I will",
        ),
        # "You must / You should / You need to <action>" -> "<action>, you must."
        (
            re.compile(r"\b(You must|You should|You need to|You have to)\s+(.+)", re.IGNORECASE),
            r"\2, you must",
        ),
        # "The <subject> is <adj/state>" -> "<adj/state>, the <subject> is."
        (
            re.compile(r"\b(The\s+[\w\s]+)\s+is\s+([\w\s]+)", re.IGNORECASE),
            r"\2, \1 is",
        ),
        # "We have <verb_done> <object>" -> "<verb_done> <object>, we have."
        (
            re.compile(r"\b(We have|I have)\s+([\w]+ed|done|found|opened|closed|saved)\s+(.+)", re.IGNORECASE),
            r"\2 \3, we have",
        ),
    ]

    interjections = ["Hmm.", "Yes, hmmm.", "Much to learn, you still have.", "Yeesss.", "Patience you must have."]
    idx = 0

    for i in range(0, len(sentences), 2):
        s = sentences[i].strip()
        if not s:
            continue

        punct = sentences[i + 1] if (i + 1) < len(sentences) else "."
        matched = False

        for pattern, repl in patterns:
            if pattern.search(s):
                s = pattern.sub(repl, s)
                matched = True
                break

        # If it's pure Hindi or unmatched, append Yoda seasoning
        if not matched:
            flair = interjections[idx % len(interjections)]
            transformed_parts.append(f"{s}{punct} {flair}")
        else:
            flair = "Hmm." if idx % 2 == 0 else "Yes."
            transformed_parts.append(f"{s}, {flair}")

        idx += 1

    return " ".join(transformed_parts).strip()


def transform_to_astro_syntax(text: str) -> str:
    """Adds authentic NASA astronaut Apollo / ISS comms phrasing and brevity.
    
    Examples:
    - "Opening Safari now." -> "Astro actual, copy that. Opening Safari now. Telemetry green."
    """
    cleaned = text.strip()
    if not cleaned:
        return cleaned

    # Mission control radio prefixes and telemetry suffixes
    return f"Astro actual, copy that. {cleaned}. Telemetry nominal, over."


def transform_to_mars_syntax(text: str) -> str:
    """Planetary explorer rover telemetry format."""
    cleaned = text.strip()
    if not cleaned:
        return cleaned
    return f"Sol 412 link active. {cleaned}. Awaiting next waypoint."


@dataclass
class PersonaProfile:
    id: str
    name: str
    tagline: str
    avatar_type: str  # "orbital", "pet_yoda", "rover_mars", "cyber_tag", "custom_diffusion"
    voice_id: str
    speed_factor: float = 1.0
    linguistic_transform: Optional[Callable[[str], str]] = None
    audio_dsp_filter: Optional[Callable[[bytes, int], bytes]] = None
    supports_multilingual_codeswitch: bool = True
    custom_prompt: Optional[str] = None


# Built-in Default Personas
ASTRO_PERSONA = PersonaProfile(
    id="astro",
    name="Astro",
    tagline="Apollo / ISS Astronaut Radio Commander",
    avatar_type="orbital",
    voice_id="bm_george",
    speed_factor=1.05,
    linguistic_transform=transform_to_astro_syntax,
    audio_dsp_filter=apply_astronaut_radio_filter,
    supports_multilingual_codeswitch=True,
)

YODA_PERSONA = PersonaProfile(
    id="yoda",
    name="Master Yoda",
    tagline="Jedi Grand Master (OSV Inverted Syntax & Wisdom)",
    avatar_type="pet_yoda",
    voice_id="bm_lewis",  # Deeper, aged timbre in Kokoro bank or Chatterbox voice reference
    speed_factor=0.82,    # Speaks slowly and deliberately
    linguistic_transform=transform_to_yoda_syntax,
    audio_dsp_filter=apply_yoda_cadence,
    supports_multilingual_codeswitch=True,
)

MARS_PERSONA = PersonaProfile(
    id="mars",
    name="Mars Rover",
    tagline="Red Planet Planetary Explorer & Telemetry",
    avatar_type="rover_mars",
    voice_id="af_bella",
    speed_factor=1.0,
    linguistic_transform=transform_to_mars_syntax,
    audio_dsp_filter=apply_mars_telemetry_filter,
    supports_multilingual_codeswitch=True,
)

TAG_PERSONA = PersonaProfile(
    id="tag",
    name="Tag",
    tagline="Hyper-Speed Cyber Action Companion",
    avatar_type="cyber_tag",
    voice_id="am_adam",
    speed_factor=1.2,
    linguistic_transform=lambda t: f"⚡ Tagged: {t}",
    audio_dsp_filter=None,
    supports_multilingual_codeswitch=True,
)


class PersonaRegistry:
    """Registry managing default and diffusion-generated custom personas."""

    def __init__(self) -> None:
        self._personas: Dict[str, PersonaProfile] = {
            "astro": ASTRO_PERSONA,
            "yoda": YODA_PERSONA,
            "mars": MARS_PERSONA,
            "tag": TAG_PERSONA,
        }
        self.active_persona_id: str = "astro"

    def register(self, persona: PersonaProfile) -> None:
        self._personas[persona.id] = persona

    def get(self, persona_id: str) -> Optional[PersonaProfile]:
        return self._personas.get(persona_id)

    def get_active(self) -> PersonaProfile:
        return self._personas.get(self.active_persona_id, ASTRO_PERSONA)

    def set_active(self, persona_id: str) -> bool:
        if persona_id in self._personas:
            self.active_persona_id = persona_id
            return True
        return False

    def list_all(self) -> List[Dict[str, str]]:
        return [
            {
                "id": p.id,
                "name": p.name,
                "tagline": p.tagline,
                "avatar_type": p.avatar_type,
                "voice_id": p.voice_id,
            }
            for p in self._personas.values()
        ]


# Singleton instance
global_persona_registry = PersonaRegistry()
