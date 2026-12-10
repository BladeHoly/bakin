"""Entry point frozen by PyInstaller into bakin-catalog.exe (the native app's engine, PLAN-1.0 B4)."""
import sys

from bakin.catalog_engine import main

if __name__ == "__main__":
    sys.exit(main())
