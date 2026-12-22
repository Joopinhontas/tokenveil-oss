"""Usage: judge.py SET RESULTS. Counts, for each family and half, the sensitive values left whole or partly in clear
and the harmless values masked by mistake. RESULTS holds all.res: one JSON line per text, spans in UTF-8 bytes."""
import json,sys,collections,os
D,base=sys.argv[1],sys.argv[2]
B=set(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'set/half-b.ids')).read().split('\n'))
for n,moitie in (('hard','a'),('hard','b'),('office','a'),('office','b'),('agent','a'),('agent','b')):
    R={}
    for l in open(f'{base}/{n}.res' if os.path.exists(f'{base}/{n}.res') else f'{base}/all.res'): r=json.loads(l); R[r['id']]=r
    tot=collections.Counter(); by=collections.defaultdict(collections.Counter); bad=0; texts=0; hit=0
    for l in open(f'{D}/{n}.jsonl'):
        c=json.loads(l)
        if moitie and (c['id'] in B)!=(moitie=='b'): continue
        r=R[c['id']]; b=c['text'].encode(); cov=bytearray(len(b))
        for s,e,*_ in r['spans']: cov[s:e]=b'\1'*(e-s)
        back=r['output']
        for k,v in r['mapping'].items(): back=back.replace(k,v)
        bad+=back!=c['text']
        def occ(x):
            w=lambda c:chr(c).isalnum() or c>127
            x=x.encode(); i=b.find(x)
            while i>=0:
                if not((i and w(b[i-1]) and w(x[0])) or (i+len(x)<len(b) and w(b[i+len(x)]) and w(x[-1]))): yield cov[i:i+len(x)]
                i=b.find(x,i+1)
        leaked=False
        for x in c['sensitive']:
            o=list(occ(x)); full=any(not any(m) for m in o); part=any(not all(m) for m in o)
            tot['s']+=1; tot['full']+=full; tot['part']+=part; leaked|=full
            for k in (c['lang'],'cat '+c['category'],'pays '+('FR' if c.get('country')=='FR' else 'US' if c.get('country')=='US' else 'autres')): by[k]['s']+=1; by[k]['full']+=full
        for x in c['safe']: tot['ok']+=1; tot['over']+=any(any(m) for m in occ(x))
        if c['sensitive']: texts+=1; hit+=leaked
    print(f"{n}{moitie and '-'+moitie}: whole in clear {tot['full']}/{tot['s']} = {100*tot['full']/tot['s']:.1f} % ; at least partly {tot['part']} = {100*tot['part']/tot['s']:.1f} % ; masked by mistake {tot['over']}/{tot['ok']} = {100*tot['over']/tot['ok']:.1f} % ; texts with a leak {hit}/{texts} ; round trips broken {bad}")
    for k,v in sorted(by.items()): print('   ',k,f"{v['full']}/{v['s']} = {100*v['full']/v['s']:.0f} %")
