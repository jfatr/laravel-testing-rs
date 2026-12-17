import json,csv,statistics
from pathlib import Path
base=Path(__file__).resolve().parent
out=base/'results'
rows=[]
for n in (1,4,8,16):
    for e in ('cli','opcache','classic','octane','worker'):
        data=json.loads((out/f'{e}-{n}.json').read_text())
        assert [(d['phase'],d['count']) for d in data]==[('http',1000),('effects',100),('browser',100)]
        assert all(d['workers']==n and d['engine']==e and d['laravel'].startswith('13.') for d in data)
        rows.extend(data)
assert len({(d['laravel'],d['php']) for d in rows})==1
allrows=[dict(round=1,**row) for row in rows]
for r in [2,3]:
    for engine in ('octane','opcache'):
        extra=json.loads((out/f'{engine}-8-round{r}.json').read_text())
        assert [x['count'] for x in extra]==[1000,100,100]
        assert all(x['workers']==8 and x['engine']==engine and x['laravel']==rows[0]['laravel'] and x['php']==rows[0]['php'] for x in extra)
        allrows.extend(dict(round=r,**row) for row in extra)
def triplet(engine,phase):
    times=[x['wall_s'] for x in allrows if x['engine']==engine and x['workers']==8 and x['phase']==phase]
    assert len(times)==3
    return times+[statistics.median(times)]
extrahtml=''
for phase,label in [('http','HTTP'),('effects','Correo y cola'),('browser','Navegador')]:
    for engine,name in [('opcache','CLI con OPcache'),('octane','Octane')]:
        values=triplet(engine,phase)
        print(phase,name,*[round(x,3) for x in values])
        extrahtml+=f'<tr><td>{label} · {name}</td>'+''.join(f'<td>{x:.3f}</td>'.replace('.',',') for x in values)+'</tr>'
with (out/'mediciones.csv').open('w',newline='') as f:
    w=csv.DictWriter(f,fieldnames=allrows[0].keys())
    w.writeheader()
    w.writerows(allrows)
state=json.loads((out/'isolation.json').read_text())
page="""<!doctype html><html lang="es"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Laravel 13 · Pruebas desde Rust</title>
<style>
body{font:16px/1.5 system-ui;color:#162e44;background:#f4f6fa;margin:4% auto;padding:0 4%;max-width:1020px}
header{color:#067466;font-weight:bold;letter-spacing:1px}h1{font-size:clamp(26px,5vw,41px);line-height:1.12;margin:16px 0}
section{background:white;border-radius:14px;padding:20px;margin:20px 0;overflow:auto}select{font:inherit;padding:6px;border-radius:7px;color:inherit;margin:4px}
table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums;white-space:nowrap}td,th{text-align:right;padding:10px 7px;border-bottom:1px solid #e6ebef}td:first-child,th:first-child{text-align:left}th{font-size:14px;color:#496175}
b{color:#067466}h2{font-size:20px;margin:0 0 10px}p{max-width:88ch}small{color:#476075}i{height:7px;display:block;background:#12a591;border-radius:6px;margin-top:5px}
</style><header>RUST PORTS &nbsp; / &nbsp; PRUEBAS LOCALES</header><h1>Cinco formas de servir Laravel desde PHP</h1>
<p>Laravel @L · PHP @P · FrankenPHP 1.14.1 · Octane 2.27.0 · Chromium 158</p>
<p>20 configuraciones y 24.000 casos sintéticos ejecutados desde Rust. Una ronda por combinación. Las diferencias pequeñas pueden deberse a variación entre ejecuciones.</p>
<label>Trabajadores <select id="jobs"><option>1</option><option>4</option><option selected>8</option><option>16</option></select></label>
<section><h2>Tiempo por lote en segundos</h2><table><thead><tr><th>Servidor</th><th>Arranque</th><th>1.000 HTTP</th><th>100 correo y cola</th><th>100 navegador</th><th>Suma sin arranque</th></tr></thead><tbody id="wall"></tbody></table>
<small>La barra representa la suma de las tres fases con la misma concurrencia. Menos tiempo es mejor.</small></section>
<section><h2>Latencia y recursos por fase</h2>
<select id="phase" aria-label="Fase"><option value="http">HTTP</option><option value="effects">Correo y cola</option><option value="browser">Navegador</option></select>
<table><thead><tr><th>Servidor</th><th>p50 ms</th><th>p95 ms</th><th>p99 ms</th><th>CPU s</th><th>RSS MiB</th></tr></thead><tbody id="metrics"></tbody></table>
<small>Percentiles por caso. CPU acumulada y pico de memoria residente de los servidores. Se excluyen Rust y Chromium. La suma de RSS puede contar memoria compartida varias veces.</small></section>
<section><h2>Control adicional con 8 trabajadores</h2>
<p>La primera ronda procede de la tabla superior. Dos rondas adicionales alternan el orden de los motores y añaden 4.800 casos. Tiempos en segundos.</p>
<table><thead><tr><th>Fase y servidor</th><th>Ronda 1</th><th>Ronda 2</th><th>Ronda 3</th><th>Mediana</th></tr></thead><tbody>@EXTRA</tbody></table></section>
<section><h2>¿Qué queda del caso anterior?</h2>
<table><thead><tr><th>Servidor</th><th>Estático heredado</th><th>Tras limpieza explícita</th></tr></thead><tbody id="isolation"></tbody></table>
<p>Prueba independiente con un trabajador. Una propiedad estática de la aplicación guarda el identificador de un caso. El siguiente comprueba si aún puede leerlo. Para usar procesos persistentes conviene repetir esta prueba con los servicios de tenant y conexiones reales.</p></section>
<h2>Cómo interpretar los tiempos</h2>
<p>El arranque va hasta la respuesta de salud en cada puerto. Se hacen comprobaciones previas de aislamiento. Cada fase incluye lanzar y cerrar el cliente Rust ya compilado en modo debug y, cuando corresponde, Chromium. El sondeo se realiza cada 25 ms. La primera petición de salud de FrankenPHP puede alcanzar solo a uno de sus trabajadores.</p>
<p>HTTP comprueba una respuesta GET. Correo y cola hace dos POST y verifica los recuentos acumulados de Mail y Queue con dobles de prueba. Navegador abre un formulario y pulsa un botón que genera los mismos efectos. Se rechazan identificadores caducados. No se mide entrega real, ejecución del trabajo, base de datos, autenticación, Next.js ni las suites privadas.</p>
<script>
const data=@DATA,checks=@CHECKS,names={cli:'CLI sin OPcache',opcache:'CLI con OPcache',classic:'FrankenPHP clásico',octane:'FrankenPHP + Octane',worker:'Worker propio'};
const el=id=>document.getElementById(id),fmt=x=>x.toLocaleString('es-ES',{minimumFractionDigits:3,maximumFractionDigits:3}),tr=a=>'<tr>'+a.map(x=>'<td>'+x+'</td>').join('')+'</tr>';
function draw(){
 const sets=Object.keys(names).map(k=>{const a=data.filter(d=>d.engine===k&&d.workers===Number(el('jobs').value)); return {k,a,sum:a.reduce((s,d)=>s+d.wall_s,0)}}).sort((a,b)=>a.sum-b.sum);
 el('wall').innerHTML=sets.map(({k,a,sum})=>tr([names[k],fmt(a[0].start_s),...a.map(d=>fmt(d.wall_s)),'<b>'+fmt(sum)+'</b><i style="width:'+100*sum/sets[4].sum+'%"></i>'])).join('');
 el('metrics').innerHTML=sets.map(({k,a})=>{const d=a.find(x=>x.phase===el('phase').value);return tr([names[k],...[d.p50_ms,d.p95_ms,d.p99_ms,d.server_cpu_s,d.rss_mib].map(fmt)])}).join('');
 el('isolation').innerHTML=Object.entries(checks).map(([k,v])=>tr([names[k],v.previous?'Sí':'No',v.after_reset?'Sí':'No'])).join('');
}
el('jobs').onchange=el('phase').onchange=draw;draw();
</script></html>"""
(out/'comparativa-laravel13.html').write_text(page.replace('@EXTRA',extrahtml).replace('@L',rows[0]['laravel']).replace('@P',rows[0]['php']).replace('@DATA',json.dumps(rows)).replace('@CHECKS',json.dumps(state)))
