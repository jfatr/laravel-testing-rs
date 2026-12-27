"""Two extra rounds for the comparison at eight workers."""
import bench,json
out=bench.ROOT/'results'
out.mkdir(exist_ok=True)
for i,pair in enumerate([('octane','opcache'),('opcache','octane')],2):
    for engine in pair:
        data=bench.test(engine,8)
        (out/f'{engine}-8-round{i}.json').write_text(json.dumps(data,indent=2))
