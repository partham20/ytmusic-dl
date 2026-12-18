"""Entry point for the standalone ytmusic-dl program that ships with the GUI (built with PyInstaller)."""

import sys

from ytmusic_dl.cli import main

if __name__ == "__main__":
    sys.exit(main())
