cmake_minimum_required(VERSION 3.16)
# Build only what main needs (also avoids a GCC 14.2 ICE in esp_lcd_panel_rgb.c)
set(COMPONENTS main)
set(PROJECT_VER "1.1.0")   # reported by STATUS; keep equal to the app's version
include($ENV{IDF_PATH}/tools/cmake/project.cmake)
project(notetaker)
