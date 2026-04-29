package main

import (
	"fmt"
	"strings"

	tea "github.com/charmbracelet/bubbletea"
	"github.com/charmbracelet/lipgloss"
)

type pane int

const (
	paneList pane = iota
	paneDetail
	paneCode
)

// detailMode controls what the right-hand panes show.
type detailMode int

const (
	modeProps detailMode = iota
	modeVerbs
)

type model struct {
	db *Database

	// indices into db.Objects for non-recycled entries (left list)
	live []int

	listIdx int

	mode    detailMode
	itemIdx int // selected verb or prop within current object

	codeOff int // scroll offset within verb code

	focus pane

	w, h int
}

func initialModel(db *Database) model {
	live := make([]int, 0, len(db.Objects))
	for i, o := range db.Objects {
		if !o.Recycled && (o.Name != "" || i == 0) {
			live = append(live, i)
		}
	}
	return model{db: db, live: live, focus: paneList, mode: modeVerbs}
}

func (m model) Init() tea.Cmd { return nil }

func (m model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := msg.(type) {
	case tea.WindowSizeMsg:
		m.w, m.h = msg.Width, msg.Height
	case tea.KeyMsg:
		switch msg.String() {
		case "q", "ctrl+c":
			return m, tea.Quit
		case "tab":
			m.focus = (m.focus + 1) % 3
		case "shift+tab":
			m.focus = (m.focus + 2) % 3
		case "v":
			m.mode = modeVerbs
			m.itemIdx, m.codeOff = 0, 0
		case "p":
			m.mode = modeProps
			m.itemIdx = 0
		case "j", "down":
			m.move(+1)
		case "k", "up":
			m.move(-1)
		case "g", "home":
			m.jump(0)
		case "G", "end":
			m.jump(1<<30)
		case "ctrl+d", "pgdown":
			m.move(+10)
		case "ctrl+u", "pgup":
			m.move(-10)
		}
	}
	return m, nil
}

func (m *model) move(d int) {
	switch m.focus {
	case paneList:
		m.listIdx = clamp(m.listIdx+d, 0, len(m.live)-1)
		m.itemIdx, m.codeOff = 0, 0
	case paneDetail:
		max := m.itemMax()
		m.itemIdx = clamp(m.itemIdx+d, 0, max)
		m.codeOff = 0
	case paneCode:
		m.codeOff = clamp(m.codeOff+d, 0, 1<<30)
	}
}

func (m *model) jump(d int) {
	switch m.focus {
	case paneList:
		m.listIdx = clamp(d, 0, len(m.live)-1)
	case paneDetail:
		m.itemIdx = clamp(d, 0, m.itemMax())
	case paneCode:
		m.codeOff = clamp(d, 0, 1<<30)
	}
}

func (m model) itemMax() int {
	o := m.currentObject()
	if o == nil {
		return 0
	}
	if m.mode == modeVerbs {
		return len(o.Verbs) - 1
	}
	return len(o.PropVals) - 1
}

func (m model) currentObject() *Object {
	if m.listIdx < 0 || m.listIdx >= len(m.live) {
		return nil
	}
	return &m.db.Objects[m.live[m.listIdx]]
}

func clamp(x, lo, hi int) int {
	if hi < lo {
		return lo
	}
	if x < lo {
		return lo
	}
	if x > hi {
		return hi
	}
	return x
}

// ----- view -----

var (
	titleStyle    = lipgloss.NewStyle().Bold(true).Foreground(lipgloss.Color("212"))
	focusBorder   = lipgloss.NewStyle().Border(lipgloss.RoundedBorder()).BorderForeground(lipgloss.Color("212"))
	unfocusBorder = lipgloss.NewStyle().Border(lipgloss.RoundedBorder()).BorderForeground(lipgloss.Color("240"))
	dimStyle      = lipgloss.NewStyle().Foreground(lipgloss.Color("240"))
	hiStyle       = lipgloss.NewStyle().Reverse(true)
)

func (m model) View() string {
	if m.w == 0 {
		return "loading..."
	}
	leftW := m.w / 3
	if leftW < 24 {
		leftW = 24
	}
	rightW := m.w - leftW - 4 // borders + padding
	topH := m.h / 2
	botH := m.h - topH - 3

	left := m.renderList(leftW-2, m.h-3)
	top := m.renderDetail(rightW-2, topH-2)
	bot := m.renderBottom(rightW-2, botH-2)

	leftBox := boxFor(m.focus == paneList).Width(leftW).Height(m.h - 3).Render(left)
	topBox := boxFor(m.focus == paneDetail).Width(rightW).Height(topH - 2).Render(top)
	botBox := boxFor(m.focus == paneCode).Width(rightW).Height(botH - 2).Render(bot)

	right := lipgloss.JoinVertical(lipgloss.Left, topBox, botBox)
	body := lipgloss.JoinHorizontal(lipgloss.Top, leftBox, right)

	help := dimStyle.Render("tab/⇧tab focus · j/k move · g/G top/bot · v/p verbs/props · q quit")
	return body + "\n" + help
}

func boxFor(focused bool) lipgloss.Style {
	if focused {
		return focusBorder
	}
	return unfocusBorder
}

func (m model) renderList(w, h int) string {
	var b strings.Builder
	b.WriteString(titleStyle.Render(fmt.Sprintf("Objects (%d)", len(m.live))) + "\n")
	visible := h - 1
	if visible < 1 {
		visible = 1
	}
	off := 0
	if m.listIdx >= visible {
		off = m.listIdx - visible + 1
	}
	for i := off; i < len(m.live) && i < off+visible; i++ {
		o := &m.db.Objects[m.live[i]]
		line := fmt.Sprintf("#%-4d %s", o.ID, o.Name)
		line = truncate(line, w)
		if i == m.listIdx {
			b.WriteString(hiStyle.Render(line))
		} else {
			b.WriteString(line)
		}
		b.WriteString("\n")
	}
	return b.String()
}

func (m model) renderDetail(w, h int) string {
	o := m.currentObject()
	if o == nil {
		return "no object"
	}
	var b strings.Builder
	b.WriteString(titleStyle.Render(fmt.Sprintf("#%d %s", o.ID, o.Name)) + "\n")
	fmt.Fprintf(&b, "parent=#%d  owner=#%d  location=#%d  flags=0x%x\n",
		o.Parent, o.Owner, o.Location, o.Flags)
	fmt.Fprintf(&b, "verbs=%d  propdefs=%d  propvals=%d\n",
		len(o.Verbs), len(o.PropDefs), len(o.PropVals))
	b.WriteString(dimStyle.Render(strings.Repeat("─", w)) + "\n")

	mode := "VERBS"
	if m.mode == modeProps {
		mode = "PROPS"
	}
	b.WriteString(titleStyle.Render(mode) + "\n")

	visible := h - 5
	if visible < 1 {
		visible = 1
	}
	off := 0
	if m.itemIdx >= visible {
		off = m.itemIdx - visible + 1
	}

	if m.mode == modeVerbs {
		for i := off; i < len(o.Verbs) && i < off+visible; i++ {
			v := &o.Verbs[i]
			line := fmt.Sprintf("%2d %s  (owner=#%d perms=0x%x)", i, v.Names, v.Owner, v.Perms)
			line = truncate(line, w)
			if i == m.itemIdx {
				b.WriteString(hiStyle.Render(line))
			} else {
				b.WriteString(line)
			}
			b.WriteString("\n")
		}
	} else {
		// Props: show propval index → name (from defining-object propdefs walk),
		// but cheap version: name from this object's propdefs offset.
		nInherited := len(o.PropVals) - len(o.PropDefs)
		for i := off; i < len(o.PropVals) && i < off+visible; i++ {
			name := ""
			if i >= nInherited && i-nInherited < len(o.PropDefs) {
				name = o.PropDefs[i-nInherited].Name
			} else {
				name = dimStyle.Render(fmt.Sprintf("(inherited %d)", i))
			}
			val := o.PropVals[i].Value.String()
			if len(val) > w/2 {
				val = val[:w/2] + "…"
			}
			line := fmt.Sprintf("%2d %-20s = %s", i, name, val)
			line = truncate(line, w)
			if i == m.itemIdx {
				b.WriteString(hiStyle.Render(line))
			} else {
				b.WriteString(line)
			}
			b.WriteString("\n")
		}
	}
	return b.String()
}

func (m model) renderBottom(w, h int) string {
	o := m.currentObject()
	if o == nil {
		return ""
	}
	var b strings.Builder
	if m.mode == modeVerbs {
		if m.itemIdx >= 0 && m.itemIdx < len(o.Verbs) {
			v := &o.Verbs[m.itemIdx]
			b.WriteString(titleStyle.Render(fmt.Sprintf("verb: %s", v.Names)) + "\n")
			lines := v.Code
			start := clamp(m.codeOff, 0, len(lines))
			for i := start; i < len(lines) && i-start < h-1; i++ {
				b.WriteString(truncate(fmt.Sprintf("%4d  %s", i+1, lines[i]), w))
				b.WriteString("\n")
			}
			if len(lines) == 0 {
				b.WriteString(dimStyle.Render("(no code / builtin)"))
			}
		}
	} else {
		if m.itemIdx >= 0 && m.itemIdx < len(o.PropVals) {
			pv := &o.PropVals[m.itemIdx]
			b.WriteString(titleStyle.Render("property value") + "\n")
			fmt.Fprintf(&b, "owner=#%d  perms=0x%x\n\n", pv.Owner, pv.Perms)
			b.WriteString(wrap(pv.Value.String(), w))
		}
	}
	return b.String()
}

func truncate(s string, w int) string {
	if w <= 0 {
		return ""
	}
	r := []rune(s)
	if len(r) <= w {
		return s
	}
	return string(r[:w-1]) + "…"
}

func wrap(s string, w int) string {
	if w <= 0 {
		return s
	}
	var b strings.Builder
	for len(s) > w {
		b.WriteString(s[:w])
		b.WriteByte('\n')
		s = s[w:]
	}
	b.WriteString(s)
	return b.String()
}
