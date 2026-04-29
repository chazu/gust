package main

// VerbDef is the verb's metadata stored on the object.
// The actual program text lives in the verbs section, keyed by (objid, idx).
type VerbDef struct {
	Names string // space-separated, may include * wildcards
	Owner int64
	Perms int    // bit flags: r=1, w=2, x=4, d=8
	Prep  int    // preposition index, -1 = none, -2 = any
	Code  []string // populated in second pass
}

type PropDef struct {
	Name string
}

// PropVal is one entry in the object's property-value list. The first N
// entries correspond to inherited properties (in parent chain order),
// remaining entries are this object's own propdefs.
type PropVal struct {
	Value Value
	Owner int64
	Perms int // r=1, w=2, c=4 (chown)
}

type Object struct {
	ID       int64
	Recycled bool

	Name     string
	Flags    int
	Owner    int64
	Location int64
	Contents int64 // first content (linked-list head)
	Next     int64 // next sibling in parent's content list
	Parent   int64
	Child    int64 // first child in parent->child list (head)
	Sibling  int64 // next sibling in same-parent list

	Verbs    []VerbDef
	PropDefs []PropDef
	PropVals []PropVal
}

type Database struct {
	Version      int
	TotalObjects int
	TotalVerbs   int
	TotalPlayers int
	Players      []int64
	Objects      []Object // index == object id; recycled marked
}
