#pragma once
// Minimal benchmark harness, the same in C++ (here) and in Rust (bench/rust), so that both measure alike:
// one warm-up run, then `Reps` timed runs of the whole scenario; the result is nanoseconds per operation
// (median, p95 and best run). Results are written as JSON for bench/compare.py.
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <functional>
#include <string>
#include <vector>

namespace Bench {

struct Result {
    std::string Name;
    double Ops = 0;
    double Median = 0, P95 = 0, Best = 0; // ns per op
};

struct Options {
    int Reps = 7;
    std::string Filter;
};

inline std::vector<Result>& Results() {
    static std::vector<Result> results;
    return results;
}

inline Options& Settings() {
    static Options options;
    return options;
}

// Keeps the optimizer from deleting work whose result is not used.
template <class T> inline void Keep(const T& value) {
#if defined(__GNUC__) || defined(__clang__)
    asm volatile("" : : "r,m"(value) : "memory");
#else
    static volatile const void* sink;
    sink = &value;
#endif
}

// Runs `body` (which does `ops` operations) and records it as `name`.
inline void Run(const std::string& name, double ops, const std::function<void()>& body) {
    if (!Settings().Filter.empty() && name.find(Settings().Filter) == std::string::npos) return;
    body(); // warm-up: caches, lazy loads, allocations
    std::vector<double> times;
    for (int i = 0; i < Settings().Reps; ++i) {
        auto start = std::chrono::steady_clock::now();
        body();
        auto end = std::chrono::steady_clock::now();
        times.push_back(std::chrono::duration<double, std::nano>(end - start).count() / ops);
    }
    std::sort(times.begin(), times.end());
    Result r{name, ops, times[times.size() / 2], times[std::min(times.size() - 1, times.size() * 95 / 100)],
             times.front()};
    std::printf("%-28s %14.1f ns/op  (p95 %.1f, best %.1f)\n", r.Name.c_str(), r.Median, r.P95, r.Best);
    std::fflush(stdout);
    Results().push_back(r);
}

inline bool WriteJson(const std::string& path, const char* language) {
    FILE* file = std::fopen(path.c_str(), "w");
    if (!file) return false;
    std::fprintf(file, "{\n  \"language\": \"%s\",\n  \"reps\": %d,\n  \"results\": [\n", language, Settings().Reps);
    for (std::size_t i = 0; i < Results().size(); ++i) {
        const Result& r = Results()[i];
        std::fprintf(file, "    {\"name\": \"%s\", \"ops\": %.0f, \"median_ns\": %.3f, \"p95_ns\": %.3f, \"best_ns\": %.3f}%s\n",
                     r.Name.c_str(), r.Ops, r.Median, r.P95, r.Best, i + 1 < Results().size() ? "," : "");
    }
    std::fprintf(file, "  ]\n}\n");
    std::fclose(file);
    return true;
}

} // namespace Bench
