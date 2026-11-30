#pragma once
#include "../finder/finder.h"
#include <dwrite.h>
#include <string>
#include <vector>
#include <memory>
#include <map>
#include <cstdint>

enum Style : uint8_t { S_TITLE, S_HEADING, S_SUBHEADING, S_BODY, S_MONO };
enum ListKind : uint8_t { L_NONE, L_BULLET, L_DASH, L_NUMBER, L_CHECK };
enum : uint8_t { A_BOLD = 1, A_ITALIC = 2, A_UNDER = 4, A_STRIKE = 8 };
inline int HiOf(uint8_t a) { return (a >> 4) & 7; }
inline uint8_t WithHi(uint8_t a, int h) { return (uint8_t)((a & 0x0F) | ((h & 7) << 4)); }
const int HI_COUNT = 5;

enum Kind : uint8_t { K_TEXT, K_ROW, K_FILE };

struct Para {
    std::wstring text;
    std::vector<uint8_t> at;
    uint8_t style = S_BODY, list = L_NONE, indent = 0;
    bool checked = false, collapsed = false;
    uint8_t kind = K_TEXT;
    std::wstring src;
};

struct Note {
    std::wstring id, folder, prevFolder;
    std::vector<Para> paras;
    ULONGLONG created = 0, modified = 0, deleted = 0;
    ULONGLONG diskTime = 0;
    bool pinned = false;
    bool dirty = false;
    struct Snap { std::vector<Para> paras; int cp, co, ap, ao; };
    std::vector<Snap> undo, redo;
    int lastEditKind = 0; ULONGLONG lastEditAt = 0;
    std::wstring Title() const;
    std::wstring Preview() const;
    bool Empty() const;
    std::wstring PlainText() const;
};

struct NFolder {
    std::wstring id, name;
    int sort = 0;
    bool group = true;
};

namespace store {
extern std::vector<std::unique_ptr<Note>> notes;
extern std::vector<NFolder> folders;
void Load();
void SaveNote(Note* n);
void SaveAllDirty();
void DeleteNoteFile(Note* n);
void SaveFolders();
bool Sync(const Note* keep);
Note* NewNote(const std::wstring& folder);
void RemoveNote(Note* n);
NFolder* FindFolder(const std::wstring& id);
std::wstring FolderName(const std::wstring& id);
ULONGLONG Now();
std::wstring Serialize(const std::vector<Para>& ps);
std::vector<Para> Deserialize(const std::wstring& s);
std::wstring AttachDir();
std::wstring AddAttachment(const std::wstring& path);
}

struct MathLine {
    bool math = false;
    std::wstring result;
    std::vector<std::pair<int, int>> vars;
};
std::vector<MathLine> EvalMath(const std::vector<Para>& ps);

namespace editor {
struct Pos { int p = 0, o = 0; };
void SetNote(Note* n);
Note* Current();
void Draw(ID2D1DeviceContext* dc, D2D1_RECT_F area);
bool OnKey(UINT vk);
void OnChar(wchar_t c);
void OnMouseDown(D2D1_POINT_2F p, bool shift, int clicks);
void OnMouseMove(D2D1_POINT_2F p, bool dragging);
bool OverChevronArea(D2D1_POINT_2F p);
void OnWheel(float dy);
void Focus(bool on);
bool Focused();
void BlinkReset();
void ToggleBlink();
void Invalidate();
void SetFormats(const std::wstring& family, const std::wstring& mono);
void SetDark(bool d);
void SetSearch(const std::wstring& q);
void ApplyStyle(int style);
void ToggleAttr(uint8_t flag);
void SetHighlight(int h);
void ToggleList(int kind);
void Indent(int d);
void ToggleChecked();
int CurrentStyle();
int CurrentList();
uint8_t CurrentAttrs();
void SelectAll();
void PlaceCaretAtEnd();
void InsertTable(int rows, int cols);
void InsertAttachment(const std::wstring& path);
enum Writing { W_PROOF, W_LIST, W_TABLE, W_UPPER, W_LOWER, W_TITLE };
bool Transform(int kind);
bool InTable();
enum TableOp { T_ADD_ROW, T_ADD_COL, T_DEL_ROW, T_DEL_COL, T_TO_TEXT };
void Table(int op);
void Undo();
void Redo();
void CaretScreenRect(D2D1_RECT_F& r);
void Copy(bool cut);
void Paste();
bool HasSelection();
struct AiRange { Note* n = nullptr; int a = 0, b = -1; std::wstring antes; bool all = false; };
AiRange AiTake();
bool AiReplace(const AiRange& r, const std::wstring& markdown);
}

void NoteEdited(Note* n);
void RequestPaint();
extern bool g_dark;
D2D1_COLOR_F Accent();
D2D1_COLOR_F AccentText();
std::wstring LongDate(ULONGLONG ft);
