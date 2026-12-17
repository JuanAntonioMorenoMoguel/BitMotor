# BitMotorBench: speed benchmarks of the C++ BitMotor (same scenarios as bench/rust). Built with -DBITMOTOR_BENCH=ON.
add_executable(BitMotorBench Main.cpp Bench.h)
target_link_libraries(BitMotorBench PRIVATE BitMotor::BitMotor)
target_include_directories(BitMotorBench PRIVATE ${PROJECT_SOURCE_DIR}/src)
