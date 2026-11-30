#pragma once
#include <winrt/Windows.UI.Composition.h>

namespace backdrop {
winrt::Windows::UI::Composition::Compositor Compositor();
winrt::Windows::UI::Composition::CompositionBrush Frost();
winrt::Windows::UI::Composition::CompositionBrush FrostFor(winrt::Windows::UI::Composition::Compositor const& c);
}
