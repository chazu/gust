package main

import (
	"fmt"
	"strings"
)

// MOO value types. The tag numbers are the on-disk type codes used by
// LambdaMOO v4. ToastStunt (v17) adds more (MAP, WAIF, ANON, BOOL...).
type ValueType int

const (
	TypeInt   ValueType = 0
	TypeObj   ValueType = 1
	TypeStr   ValueType = 2
	TypeErr   ValueType = 3
	TypeList  ValueType = 4
	TypeClear ValueType = 5
	TypeNone  ValueType = 6
	TypeFloat ValueType = 9
	TypeMap   ValueType = 10
)

type Value struct {
	Type ValueType
	Int  int64    // INT, OBJ, ERR
	Str  string   // STR
	Flt  float64  // FLOAT
	List []Value  // LIST
}

func (v Value) String() string {
	switch v.Type {
	case TypeInt:
		return fmt.Sprintf("%d", v.Int)
	case TypeObj:
		return fmt.Sprintf("#%d", v.Int)
	case TypeStr:
		return fmt.Sprintf("%q", v.Str)
	case TypeErr:
		return errName(int(v.Int))
	case TypeFloat:
		return fmt.Sprintf("%g", v.Flt)
	case TypeList:
		parts := make([]string, len(v.List))
		for i, e := range v.List {
			parts[i] = e.String()
		}
		return "{" + strings.Join(parts, ", ") + "}"
	case TypeMap:
		var parts []string
		for i := 0; i+1 < len(v.List); i += 2 {
			parts = append(parts, v.List[i].String()+" -> "+v.List[i+1].String())
		}
		if len(v.List)%2 == 1 {
			parts = append(parts, v.List[len(v.List)-1].String()+" -> ???")
		}
		return "[" + strings.Join(parts, ", ") + "]"
	case TypeClear:
		return "<clear>"
	case TypeNone:
		return "<none>"
	}
	return fmt.Sprintf("<unknown:%d>", v.Type)
}

func errName(n int) string {
	names := []string{
		"E_NONE", "E_TYPE", "E_DIV", "E_PERM", "E_PROPNF", "E_VERBNF",
		"E_VARNF", "E_INVIND", "E_RECMOVE", "E_MAXREC", "E_RANGE",
		"E_ARGS", "E_NACC", "E_INVARG", "E_QUOTA", "E_FLOAT",
	}
	if n >= 0 && n < len(names) {
		return names[n]
	}
	return fmt.Sprintf("E_?(%d)", n)
}
