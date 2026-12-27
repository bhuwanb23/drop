package service

import (
	"context"
	"testing"
)

// Greeter greets people.
type Greeter struct {
	Name string
}

type Speaker interface {
	Speak() string
}

type Handler func(ctx context.Context) error

const DefaultTimeout = 30

var cache = map[string]int{}

func NewGreeter(name string) *Greeter {
	// BODY_MARKER_GO
	return &Greeter{Name: name}
}

func (g *Greeter) Greet() string {
	return "hi " + g.Name
}

func (g *Greeter) secret() string {
	return "shh"
}

func TestNewGreeter(t *testing.T) {
	_ = NewGreeter("x")
}

func BenchmarkGreet(b *testing.B) {
	for i := 0; i < b.N; i++ {
		_ = b.N
	}
}

func useContext() {
	_ = context.Background()
}
