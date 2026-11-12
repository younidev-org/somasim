# The upstream project helper builds the ROOT dictionary used by native VTK export.
cmake_minimum_required(VERSION 3.19.3)
project(somasim-engine LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 14)
find_package(BioDynaMo REQUIRED)
include(${BDM_USE_FILE})
include_directories(src)
bdm_add_executable(somasim-engine
  HEADERS "${CMAKE_CURRENT_SOURCE_DIR}/src/simulation.h"
  SOURCES "${CMAKE_CURRENT_SOURCE_DIR}/src/main.cc"
  LIBRARIES ${BDM_REQUIRED_LIBRARIES})
