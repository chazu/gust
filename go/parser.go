package main

import (
	"bufio"
	"fmt"
	"io"
	"os"
	"regexp"
	"strconv"
	"strings"
)

type scanner struct {
	r    *bufio.Reader
	line int
}

func newScanner(r io.Reader) *scanner {
	return &scanner{r: bufio.NewReaderSize(r, 1<<16)}
}

// next returns the next line with its trailing newline removed.
// MOO dumps use bare \n. Lines may legitimately be empty (e.g., empty string
// values, the "old handles" line on objects).
func (s *scanner) next() (string, error) {
	line, err := s.r.ReadString('\n')
	if err != nil && (err != io.EOF || line == "") {
		return "", err
	}
	s.line++
	return strings.TrimRight(line, "\n\r"), nil
}

func (s *scanner) nextInt() (int64, error) {
	l, err := s.next()
	if err != nil {
		return 0, err
	}
	n, err := strconv.ParseInt(strings.TrimSpace(l), 10, 64)
	if err != nil {
		return 0, fmt.Errorf("line %d: expected int, got %q: %w", s.line, l, err)
	}
	return n, nil
}

func (s *scanner) nextFloat() (float64, error) {
	l, err := s.next()
	if err != nil {
		return 0, err
	}
	return strconv.ParseFloat(strings.TrimSpace(l), 64)
}

var versionRe = regexp.MustCompile(`Format Version (\d+)`)

// ParseHeader reads only the version banner, leaving the rest unread.
// Useful for the v17 "not supported, here's what we know" path.
func ParseHeader(path string) (int, error) {
	f, err := os.Open(path)
	if err != nil {
		return 0, err
	}
	defer f.Close()
	br := bufio.NewReader(f)
	first, err := br.ReadString('\n')
	if err != nil {
		return 0, err
	}
	m := versionRe.FindStringSubmatch(first)
	if m == nil {
		return 0, fmt.Errorf("not a MOO database: %q", strings.TrimSpace(first))
	}
	v, _ := strconv.Atoi(m[1])
	return v, nil
}

// Parse reads a LambdaMOO v4 database. Returns (db, version, err).
// If version != 4, returns ErrUnsupportedVersion with the parsed version
// so the caller can show diagnostics.
func Parse(path string) (*Database, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	s := newScanner(f)

	first, err := s.next()
	if err != nil {
		return nil, err
	}
	m := versionRe.FindStringSubmatch(first)
	if m == nil {
		return nil, fmt.Errorf("not a MOO database: %q", first)
	}
	version, _ := strconv.Atoi(m[1])
	if version != 4 && version != 5 {
		return &Database{Version: version}, fmt.Errorf("unsupported version %d (only v4/v5 supported)", version)
	}

	db := &Database{Version: version}
	if db.TotalObjects, err = readInt(s); err != nil {
		return nil, err
	}
	if db.TotalVerbs, err = readInt(s); err != nil {
		return nil, err
	}
	// dummy field
	if _, err = s.nextInt(); err != nil {
		return nil, err
	}
	if db.TotalPlayers, err = readInt(s); err != nil {
		return nil, err
	}
	for i := 0; i < db.TotalPlayers; i++ {
		p, err := s.nextInt()
		if err != nil {
			return nil, err
		}
		db.Players = append(db.Players, p)
	}

	db.Objects = make([]Object, db.TotalObjects)
	for i := 0; i < db.TotalObjects; i++ {
		obj, err := readObject(s)
		if err != nil {
			return nil, fmt.Errorf("object %d: %w", i, err)
		}
		if !obj.Recycled && obj.ID >= 0 && int(obj.ID) < db.TotalObjects {
			db.Objects[obj.ID] = obj
		} else if obj.Recycled {
			// keep slot empty; mark with a sentinel
			db.Objects[i] = Object{ID: int64(i), Recycled: true}
		}
	}

	// Verb programs: total_verbs entries of "#OBJ:IDX\n...\n.\n"
	for i := 0; i < db.TotalVerbs; i++ {
		hdr, err := s.next()
		if err != nil {
			return nil, fmt.Errorf("verb program %d header: %w", i, err)
		}
		hdr = strings.TrimSpace(hdr)
		hdr = strings.TrimPrefix(hdr, "#")
		colon := strings.IndexByte(hdr, ':')
		if colon < 0 {
			return nil, fmt.Errorf("verb program %d: bad header %q", i, hdr)
		}
		oid, err1 := strconv.ParseInt(hdr[:colon], 10, 64)
		idx, err2 := strconv.Atoi(hdr[colon+1:])
		if err1 != nil || err2 != nil {
			return nil, fmt.Errorf("verb program %d: bad header %q", i, hdr)
		}
		var code []string
		for {
			l, err := s.next()
			if err != nil {
				return nil, fmt.Errorf("verb program %d body: %w", i, err)
			}
			if l == "." {
				break
			}
			code = append(code, l)
		}
		if oid >= 0 && int(oid) < len(db.Objects) && idx < len(db.Objects[oid].Verbs) {
			db.Objects[oid].Verbs[idx].Code = code
		}
	}

	// We deliberately stop here. After verb programs come the task queue,
	// suspended tasks, connections, etc. — not needed for inspection.
	return db, nil
}

func readInt(s *scanner) (int, error) {
	n, err := s.nextInt()
	return int(n), err
}

func readObject(s *scanner) (Object, error) {
	hdr, err := s.next()
	if err != nil {
		return Object{}, err
	}
	hdr = strings.TrimSpace(hdr)
	if !strings.HasPrefix(hdr, "#") {
		return Object{}, fmt.Errorf("expected object header, got %q", hdr)
	}
	// Recycled objects: "#N recycled"
	if strings.Contains(hdr, "recycled") {
		idStr := strings.TrimPrefix(strings.Fields(hdr)[0], "#")
		id, _ := strconv.ParseInt(idStr, 10, 64)
		return Object{ID: id, Recycled: true}, nil
	}
	id, err := strconv.ParseInt(strings.TrimPrefix(hdr, "#"), 10, 64)
	if err != nil {
		return Object{}, fmt.Errorf("bad obj id in %q: %w", hdr, err)
	}

	o := Object{ID: id}
	if o.Name, err = s.next(); err != nil {
		return o, err
	}
	// "old handles" — historically used, now always empty
	if _, err = s.next(); err != nil {
		return o, err
	}
	for _, p := range []*int64{nil, &o.Owner, &o.Location, &o.Contents, &o.Next, &o.Parent, &o.Child, &o.Sibling} {
		v, err := s.nextInt()
		if err != nil {
			return o, err
		}
		if p == nil {
			o.Flags = int(v)
		} else {
			*p = v
		}
	}

	nv, err := s.nextInt()
	if err != nil {
		return o, err
	}
	o.Verbs = make([]VerbDef, nv)
	for i := range o.Verbs {
		if o.Verbs[i].Names, err = s.next(); err != nil {
			return o, err
		}
		if o.Verbs[i].Owner, err = s.nextInt(); err != nil {
			return o, err
		}
		v, err := s.nextInt()
		if err != nil {
			return o, err
		}
		o.Verbs[i].Perms = int(v)
		v, err = s.nextInt()
		if err != nil {
			return o, err
		}
		o.Verbs[i].Prep = int(v)
	}

	npd, err := s.nextInt()
	if err != nil {
		return o, err
	}
	o.PropDefs = make([]PropDef, npd)
	for i := range o.PropDefs {
		if o.PropDefs[i].Name, err = s.next(); err != nil {
			return o, err
		}
	}

	npv, err := s.nextInt()
	if err != nil {
		return o, err
	}
	o.PropVals = make([]PropVal, npv)
	for i := range o.PropVals {
		v, err := readValue(s)
		if err != nil {
			return o, fmt.Errorf("propval %d: %w", i, err)
		}
		o.PropVals[i].Value = v
		if o.PropVals[i].Owner, err = s.nextInt(); err != nil {
			return o, err
		}
		p, err := s.nextInt()
		if err != nil {
			return o, err
		}
		o.PropVals[i].Perms = int(p)
	}

	return o, nil
}

func readValue(s *scanner) (Value, error) {
	t, err := s.nextInt()
	if err != nil {
		return Value{}, err
	}
	v := Value{Type: ValueType(t)}
	switch v.Type {
	case TypeInt, TypeObj, TypeErr:
		v.Int, err = s.nextInt()
	case TypeStr:
		v.Str, err = s.next()
	case TypeFloat:
		v.Flt, err = s.nextFloat()
	case TypeList:
		n, err2 := s.nextInt()
		if err2 != nil {
			return v, err2
		}
		v.List = make([]Value, n)
		for i := range v.List {
			v.List[i], err = readValue(s)
			if err != nil {
				return v, err
			}
		}
	case TypeMap:
		n, err2 := s.nextInt()
		if err2 != nil {
			return v, err2
		}
		v.List = make([]Value, n)
		for i := range v.List {
			v.List[i], err = readValue(s)
			if err != nil {
				return v, err
			}
		}
	case TypeClear, TypeNone:
		// no payload
	default:
		return v, fmt.Errorf("unknown value type %d at line %d", t, s.line)
	}
	return v, err
}
