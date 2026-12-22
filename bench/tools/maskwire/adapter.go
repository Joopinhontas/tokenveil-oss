// maskwire adapter: JSONL on stdin, JSONL on stdout, spans in UTF-8 bytes (native in Go).
// Uses the detection engine directly (internal/detect), with the same options as the
// default proxy (config.Defaults().Detect) and the default policy of a tenant
// (policy.New(Enforce, Mask): everything masked except IPPrivate), following the loop of
// Session.maskField: spans that do not overlap, decision by type and score.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"

	"github.com/Guilherme-Ciano/maskwire/internal/config"
	"github.com/Guilherme-Ciano/maskwire/internal/detect"
	"github.com/Guilherme-Ciano/maskwire/internal/policy"
)

type in struct {
	ID   json.RawMessage `json:"id"`
	Text string          `json:"text"`
}

type out struct {
	ID      json.RawMessage   `json:"id"`
	Mapping map[string]string `json:"mapping"`
	Output  string            `json:"output"`
	Spans   [][]any           `json:"spans"`
}

func main() {
	cfg := config.Defaults().Detect
	det := detect.New(detect.Options{
		Regions:           cfg.Regions,
		PhoneBudget:       cfg.PhoneBudget,
		DisablePhone:      cfg.DisablePhone,
		KeepReservedEmail: cfg.KeepReservedEmail,
		Names:             cfg.Names,
		DisableSecrets:    cfg.DisableSecrets,
	})
	pol := policy.New(policy.Enforce, policy.Mask)

	sc := bufio.NewScanner(os.Stdin)
	sc.Buffer(make([]byte, 1<<20), 64<<20)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	enc := json.NewEncoder(w)
	enc.SetEscapeHTML(false)
	for sc.Scan() {
		line := sc.Bytes()
		if len(line) == 0 {
			continue
		}
		var r in
		if err := json.Unmarshal(line, &r); err != nil {
			fmt.Fprintln(os.Stderr, "ligne illisible:", err)
			continue
		}
		text := []byte(r.Text)
		spans := det.Detect(nil, text)
		o := out{ID: r.ID, Mapping: map[string]string{}, Output: r.Text, Spans: [][]any{}}
		last := 0
		for _, sp := range spans {
			if sp.Start < last || sp.End > len(text) {
				continue
			}
			if pol.Decide(sp.Type, sp.Score) == policy.Allow {
				continue
			}
			o.Spans = append(o.Spans, []any{sp.Start, sp.End, sp.Type.String(), sp.Score})
			last = sp.End
		}
		if err := enc.Encode(o); err != nil {
			fmt.Fprintln(os.Stderr, "ecriture:", err)
			os.Exit(1)
		}
	}
	if err := sc.Err(); err != nil {
		fmt.Fprintln(os.Stderr, "lecture:", err)
		os.Exit(1)
	}
}
