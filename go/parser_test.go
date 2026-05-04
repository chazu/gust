package main

import "testing"

func TestParseLambdaCore(t *testing.T) {
	db, err := Parse("../LambdaCore-12Apr99.db")
	if err != nil {
		t.Fatalf("parse: %v", err)
	}
	t.Logf("v=%d objs=%d verbs=%d players=%d",
		db.Version, db.TotalObjects, db.TotalVerbs, db.TotalPlayers)
	for i := 0; i < 5 && i < len(db.Objects); i++ {
		o := db.Objects[i]
		t.Logf("#%d %q parent=%d verbs=%d props=%d",
			o.ID, o.Name, o.Parent, len(o.Verbs), len(o.PropVals))
	}
	if db.TotalObjects == 0 {
		t.Fatal("no objects parsed")
	}
	// spot-check: #0 should be "The System Object"
	if db.Objects[0].Name != "The System Object" {
		t.Errorf("obj 0 name = %q, want %q", db.Objects[0].Name, "The System Object")
	}
	// verify some verb code got attached
	withCode := 0
	for _, o := range db.Objects {
		for _, v := range o.Verbs {
			if len(v.Code) > 0 {
				withCode++
			}
		}
	}
	t.Logf("verbs with code: %d / %d", withCode, db.TotalVerbs)
	if withCode == 0 {
		t.Error("no verb code attached")
	}
}

func TestParseHellcore(t *testing.T) {
	db, err := Parse("../hellcore.db")
	if err != nil {
		t.Fatalf("parse: %v", err)
	}
	if db.Version != 5 {
		t.Errorf("version = %d, want 5", db.Version)
	}
	if db.TotalObjects != 373 {
		t.Errorf("total_objects = %d, want 373", db.TotalObjects)
	}
	if db.TotalVerbs != 4380 {
		t.Errorf("total_verbs = %d, want 4380", db.TotalVerbs)
	}
	if db.Objects[0].Name != "The System Object" {
		t.Errorf("obj 0 name = %q, want %q", db.Objects[0].Name, "The System Object")
	}
	// verify some verb code got attached
	withCode := 0
	for _, o := range db.Objects {
		for _, v := range o.Verbs {
			if len(v.Code) > 0 {
				withCode++
			}
		}
	}
	t.Logf("v=%d objs=%d verbs=%d with_code=%d",
		db.Version, db.TotalObjects, db.TotalVerbs, withCode)
	if withCode == 0 {
		t.Error("no verb code attached")
	}
}
