# How the window of the disk image looks, for dmgbuild. packaging/installer.py draws the picture, with room for these two icons.
app = defines["app"]  # noqa: F821, dmgbuild provides it
files = [app]; symlinks = {"Applications": "/Applications"}; format = "UDZO"; filesystem = "HFS+"
icon = "packaging/macos/nyckel.icns"; background = "packaging/macos/disk.png"  # and disk@2x.png beside it
default_view = "icon-view"; window_rect = ((220, 160), (640, 428)); icon_size = 112; text_size = 13  # 28 of the height is the title bar
icon_locations = {"Nyckel.app": (160, 226), "Applications": (480, 226)}
