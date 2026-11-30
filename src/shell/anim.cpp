#include "shell.h"
#include <cmath>

double anim::Now() {
    static LARGE_INTEGER f{};
    if (!f.QuadPart) QueryPerformanceFrequency(&f);
    LARGE_INTEGER c; QueryPerformanceCounter(&c);
    return (double)c.QuadPart * 1000.0 / (double)f.QuadPart;
}

float anim::Bezier(float t, float x1, float y1, float x2, float y2) {
    if (t <= 0) return 0;
    if (t >= 1) return 1;
    auto bx = [&](float u) { float v = 1 - u; return 3 * v * v * u * x1 + 3 * v * u * u * x2 + u * u * u; };
    auto by = [&](float u) { float v = 1 - u; return 3 * v * v * u * y1 + 3 * v * u * u * y2 + u * u * u; };
    auto dx = [&](float u) { float v = 1 - u; return 3 * v * v * x1 + 6 * v * u * (x2 - x1) + 3 * u * u * (1 - x2); };
    float u = t;
    for (int i = 0; i < 6; i++) { float e = bx(u) - t, d = dx(u); if (std::fabs(e) < 1e-4f) break; if (std::fabs(d) < 1e-6f) break; u -= e / d; }
    if (u < 0 || u > 1 || std::fabs(bx(u) - t) > 1e-3f) {
        float lo = 0, hi = 1; u = t;
        for (int i = 0; i < 30; i++) { float x = bx(u); if (std::fabs(x - t) < 1e-5f) break; if (x < t) lo = u; else hi = u; u = (lo + hi) / 2; }
    }
    return by(u);
}

float anim::Ease(float t) { return Bezier(t, 0.25f, 0.1f, 0.25f, 1.0f); }
float anim::EaseInOut(float t) { return Bezier(t, 0.42f, 0.0f, 0.58f, 1.0f); }
float anim::EaseOut(float t) { return Bezier(t, 0.0f, 0.0f, 0.58f, 1.0f); }

float anim::Spring(float tSec, float response, float damping) {
    if (tSec <= 0) return 0;
    float w = 2 * 3.14159265f / response;
    if (damping >= 1) return 1 - (1 + w * tSec) * std::exp(-w * tSec);
    float wd = w * std::sqrt(1 - damping * damping);
    return 1 - std::exp(-damping * w * tSec) * (std::cos(wd * tSec) + damping * w / wd * std::sin(wd * tSec));
}

static float OutExpo(float t) { return t >= 1 ? 1.f : 1 - std::pow(2.f, -10 * t); }

bool anim::reduceMotion = false;

anim::Panel anim::PanelIn(double ms) {
    float t = (float)(ms / 1000.0);
    Panel p;
    if (reduceMotion) return p;
    if (liquid::On()) {
        p.fade = EaseOut(std::min(1.f, t / 0.08f));
        p.scale = 0.98f + 0.02f * OutExpo(std::min(1.f, t / 0.30f));
        p.done = ms >= 300;
        return p;
    }
    p.fade = Ease(std::min(1.f, t / 0.18f));
    p.scale = 0.96f + 0.04f * Spring(t, 0.30f, 0.78f);
    p.done = ms >= 520;
    return p;
}

anim::Panel anim::PanelOut(double ms) {
    if (reduceMotion) {
        Panel p;
        float u = std::min(1.f, (float)(ms / 120.0));
        p.fade = 1 - u; p.done = ms >= 120;
        return p;
    }
    if (liquid::On()) {
        Panel p;
        float u = std::min(1.f, (float)(ms / 100.0));
        p.fade = 1 - OutExpo(u);
        p.scale = 0.98f + 0.02f * (1 - u);
        p.done = ms >= 100;
        return p;
    }
    float t = 1 - std::min(1.f, (float)(ms / PANEL_OUT_MS));
    Panel p;
    p.fade = t * t;
    p.scale = 0.96f + 0.04f * p.fade;
    p.done = ms >= PANEL_OUT_MS;
    return p;
}

anim::Panel anim::CCIn(double ms) {
    float t = (float)(ms / 1000.0);
    Panel p;
    p.fade = EaseOut(std::min(1.f, t / 0.25f));
    p.scale = reduceMotion ? 1.f : 0.95f + 0.05f * Bezier(std::min(1.f, t / 0.10f), 0.2f, 0.9f, 0.3f, 1);
    p.done = ms >= 260;
    return p;
}
anim::Panel anim::CCOut(double ms) {
    Panel p;
    float D = reduceMotion ? 270.f : 220.f;
    float u = std::min(1.f, (float)(ms / D));
    p.fade = 1 - u;
    p.scale = reduceMotion ? 1.f : 1 - 0.12f * EaseInOut(u);
    p.done = ms >= D;
    return p;
}

float anim::SpringDuration(float response, float damping) {
    for (float t = 0.05f; t < 4; t += 0.01f) {
        bool settled = true;
        for (float u = t; u < t + 0.3f; u += 0.02f) if (std::fabs(1 - Spring(u, response, damping)) > 0.001f) { settled = false; break; }
        if (settled) return t;
    }
    return 4;
}

double anim::Tick() {
    using Fn = void(WINAPI*)(PULONGLONG);
    static Fn fn = (Fn)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "QueryInterruptTimePrecise");
    if (!fn) return (double)GetTickCount();
    ULONGLONG t = 0; fn(&t);
    static double offset = (double)t / 10000.0 - (double)GetTickCount();
    return (double)t / 10000.0 - offset;
}
