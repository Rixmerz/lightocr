import json,re,glob,unicodedata,sys
T=json.load(open('truth.json'));n=lambda s:re.sub(r'\s','',s).replace('–','-').replace('—','-')
strip=lambda s:''.join(c for c in unicodedata.normalize('NFD',s) if not unicodedata.combining(c))
def kinds(d):
  for f in d['filas']:
    yield 'ruta',f['raw'][0];yield 'ruta',f['raw'][1];yield 'pct',f['raw'][2];yield 'monto',f['raw'][3];yield 'fecha',f['raw'][4];yield 'fecha',f['raw'][5];yield 'clases',f['clases']
  yield 'fecha',d['raw'][1]; yield 'num',d['raw'][0]
from collections import Counter
for tag in sys.argv[1:]:
  for q in ('limpio','malo'):
    ok=Counter();tot=Counter();tl=0;miss=[]
    for k,d in T.items():
      t=n(open(f'docs/{k}.txt' if tag=='pdf' else f'docs/{k}_{q}.{tag}.txt').read())
      c=Counter(kinds(d))
      for (kd,v),m in c.items():
        g=min(m,t.count(n(v)));ok[kd]+=g;tot[kd]+=m
        if kd=='ruta': tl+=min(m,strip(t).count(strip(n(v))))
        if g<m: miss.append(v)
    print(tag,q,{k:f'{ok[k]}/{tot[k]}' for k in tot},'ruta sin tildes',tl,'| fallos:',miss[:9])
    print(' total',sum(ok.values()),'/',sum(tot.values()))
