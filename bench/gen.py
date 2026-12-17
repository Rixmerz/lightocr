import random,json,subprocess,os
from PIL import Image,ImageFilter
import numpy as np
random.seed(7);np.random.seed(7);os.makedirs('docs',exist_ok=True)
M="enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre".split()
A="JAN FEB MAR APR MAY JUN JUL AUG SEP OCT NOV DEC".split()
C=["Santiago","Bogotá","Concepción","Viña del Mar","São Paulo","Asunción","Cancún","Ñuñoa","Madrid","Lima","Iquique","Córdoba"]
fm=[lambda y,m,d:f"{d:02}/{m:02}/{y}",lambda y,m,d:f"{d:02}-{m:02}-{y}",lambda y,m,d:f"{d} de {M[m-1]} de {y}",lambda y,m,d:f"{d:02}{A[m-1]}{y%100}",lambda y,m,d:f"{y}-{m:02}-{d:02}"]
P="El presente convenio regula las condiciones de comisión aplicables a las ventas efectuadas por la agencia durante el período señalado. Quedan excluidos los boletos de niños menores de dos años, las tarifas corporativas y las emisiones realizadas fuera de Chile. La liquidación se efectuará dentro de los diez días hábiles siguientes al cierre de cada mes, según el código de conciliación informado por la compañía. "
def dt():
  y,m,d=random.choice([2026,2027,2028]),random.randint(1,12),random.randint(1,28);return random.choice(fm)(y,m,d),f"{y}-{m:02}-{d:02}"
truth={}
for k in range(4):
  n=[4,8,14,22][k];rows=[];t=[]
  for _ in range(n):
    a,b=random.sample(C,2);p=random.choice([f"{random.randint(1,15)}",f"{random.randint(0,9)},{random.randint(1,99):02}"]);f,fi=dt();g,gi=dt();cl=", ".join(random.sample("ABCDFHJKLMQVWY",3));mo=random.randint(10000,9999999)
    ms=f"${mo:,}".replace(",",".");rows.append((f"{a} – {b}",cl,p+"%",ms,f,g));t.append(dict(ruta=f"{a} – {b}",clases=cl,comision=float(p.replace(',','.')),monto=mo,desde=fi,hasta=gi,raw=[a,b,p+"%",ms,f,g]))
  s,si=dt();num=f"{random.randint(1000,9999)}-Ñ"
  truth[f"d{k}"]=dict(numero=num,firma=si,raw=[num,s],filas=t)
  open(f'docs/d{k}.html','w').write("<meta charset=utf8><style>@page{size:A4;margin:16mm}body{font:9pt Arial}td,th{white-space:nowrap;border:1px solid #555;padding:3px 5px}table{border-collapse:collapse}</style>"+f"<h2>Convenio de Comisión N.º {num}</h2><p>Aerolínea Ficticia Ñandú S.A. — Fecha de firma: {s}</p><p>{P*2}</p><table><tr><th>Ruta</th><th>Clases</th><th>Comisión</th><th>Monto CLP</th><th>Desde</th><th>Hasta</th></tr>"+"".join("<tr>"+"".join(f"<td>{c}</td>" for c in r)+"</tr>" for r in rows)+f"</table><p>{P*(3 if n<15 else 1)}</p>")
json.dump(truth,open('truth.json','w'),ensure_ascii=False)
ch="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
for k in range(4):
  subprocess.run([ch,"--headless","--disable-gpu",f"--user-data-dir={os.getcwd()}/chrome","--no-pdf-header-footer",f"--print-to-pdf=docs/d{k}.pdf",f"file://{os.getcwd()}/docs/d{k}.html"],capture_output=True,timeout=40)
  subprocess.run(["pdftoppm","-r","150","-png","-singlefile",f"docs/d{k}.pdf",f"docs/d{k}_limpio"],check=True)
  subprocess.run(f"pdftotext -layout docs/d{k}.pdf docs/d{k}.txt; pdfinfo docs/d{k}.pdf | grep Pages",shell=True)
  im=Image.open(f"docs/d{k}_limpio.png").convert("L");w,h=im.size
  im=im.resize((int(w*.73),int(h*.73))).rotate(random.choice([-1.2,.9,1.3]),fillcolor=245,resample=Image.BICUBIC).filter(ImageFilter.GaussianBlur(.6))
  x=np.asarray(im).astype(float);x=x*.8+35+np.random.normal(0,9,x.shape)
  Image.fromarray(x.clip(0,255).astype('uint8')).convert("RGB").save(f"docs/d{k}_malo.jpg",quality=45)
# La foto de 24 megapíxeles que usa measure.mjs.
Image.open("docs/d2_limpio.png").convert("RGB").resize((4120,5830),Image.BICUBIC).save("docs/foto24.jpg",quality=85)
