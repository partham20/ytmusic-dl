"""Optional settings file and environment variables.

File: ~/.config/ytmusic-dl/config.toml (Linux/macOS) or %APPDATA%\\ytmusic-dl\\config.toml (Windows):

    [defaults]
    format = "opus"
    bitrate = "best"
    outdir = "~/Music"

    [spotify]
    client_id = "..."
    client_secret = "..."

Environment variables SPOTIFY_CLIENT_ID / SPOTIFY_CLIENT_SECRET win over the file.
"""

from __future__ import annotations

import os
import sys

if sys.version_info >= (3, 11):
    import tomllib
else:  # pragma: no cover
    import tomli as tomllib


def default_path() -> str:
    base = os.environ.get("APPDATA") if os.name == "nt" else os.environ.get("XDG_CONFIG_HOME")
    base = base or os.path.join(os.path.expanduser("~"), ".config")
    return os.path.join(base, "ytmusic-dl", "config.toml")


def load(path: str | None = None, env=os.environ) -> dict:
    """Returns {'defaults': {...}, 'spotify': {'client_id':..., 'client_secret':...}}."""
    path = path or env.get("YTMUSIC_DL_CONFIG") or default_path()
    data = {}
    if os.path.exists(path):
        with open(path, "rb") as f:
            data = tomllib.load(f)
    defaults = dict(data.get("defaults", {}))
    if "outdir" in defaults:
        defaults["outdir"] = os.path.expanduser(defaults["outdir"])
    spotify = dict(data.get("spotify", {}))
    for key, var in (("client_id", "SPOTIFY_CLIENT_ID"), ("client_secret", "SPOTIFY_CLIENT_SECRET")):
        if env.get(var):
            spotify[key] = env[var]
    return {"defaults": defaults, "spotify": spotify}
