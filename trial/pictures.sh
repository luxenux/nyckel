#!/bin/bash
set -eu; cd trial/panel; (grep -v '^//!' ../../src/panel.rs; echo 'use objc2_app_kit::{NSBitmapImageRep, NSBitmapImageFileType, NSDeviceRGBColorSpace};'; cat extra.rs) > src/panel.rs; cargo run
