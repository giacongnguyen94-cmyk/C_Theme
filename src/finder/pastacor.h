#pragma once
#include <d2d1_1.h>
#include <string>
#include <vector>

namespace pastacor {
const int COUNT = 9;
extern const COLORREF colors[COUNT];
extern const wchar_t* names[COUNT];
struct Info { int color = -1; std::wstring emoji; };
bool Get(const std::wstring& path, Info& out);
void Set(const std::wstring& path, int color, const std::wstring& emoji, bool tahoe);
bool Draw(ID2D1DeviceContext* dc, const std::wstring& path, D2D1_RECT_F box, bool tahoe);
bool DrawInfo(ID2D1DeviceContext* dc, const Info& in, D2D1_RECT_F box, bool tahoe);
bool DrawColor(ID2D1DeviceContext* dc, int color, D2D1_RECT_F box, bool tahoe);
const std::vector<std::wstring>& Emojis();
}
