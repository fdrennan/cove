# __HOST__: Quake Watch - the world's earthquakes this week, and the law they keep.
#
# The US Geological Survey publishes every earthquake it locates, worldwide, as
# a live feed. Count them by size and one of seismology's oldest laws appears:
# Gutenberg-Richter, log10 N(>= M) = a - b M. Each step up in magnitude is
# about ten times rarer (b near 1). b is estimated here the standard way:
#   Mc, the magnitude of completeness - below it the network misses quakes -
#        by maximum curvature: the most common 0.1-magnitude bin. That is
#        the completeness of the dense networks (California, Alaska), where
#        most of the feed's small quakes come from; the world as a whole is
#        complete only from about M4.5, so a worldwide fit starts there.
#        Fitted from the max-curvature Mc instead, a week's feed gave
#        b = 0.49 and 41 M8 quakes a year (2026-11-28); from M4.5, 30 days
#        give b = 1.05 +/- 0.05 and about one, as the record has it;
#   b    by Aki's maximum likelihood, log10(e) / (mean(M) - (Mc - 0.05)),
#        over the quakes at or above Mc, with Aki's error b / sqrt(n).
# Insurers and civil engineers turn the same fit into how often a large one is
# to be expected. run.sh restarts the server when this file is saved.
using HTTP, JSON3, Statistics
include(joinpath(@__DIR__, "log.jl"))

const ROOT = @__DIR__
const STATIC = joinpath(ROOT, "static")
const PORT = parse(Int, ENV["PORT"])
const STARTED = time()
const TYPES = Dict(".html" => "text/html; charset=utf-8", ".js" => "text/javascript; charset=utf-8", ".css" => "text/css; charset=utf-8", ".json" => "application/json", ".svg" => "image/svg+xml", ".png" => "image/png")
const FEEDS = Dict("day" => "all_day", "week" => "all_week", "month" => "2.5_month")
const USGS = "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/"
const WORLD_MC = 4.5  # the magnitude the whole world is complete from
const CACHE = Dict{String,Tuple{Float64,Any}}()  # feed -> (fetched at, quakes)
const CACHE_LOCK = ReentrantLock()

json(x; status = 200) = HTTP.Response(status, ["Content-Type" => "application/json", "Cache-Control" => "no-cache"], JSON3.write(x))

# The feed's quakes, fetched at most every five minutes (the feed updates
# every minute; nobody needs it faster than that here).
function quakes(feed)
    lock(CACHE_LOCK) do
        hit = get(CACHE, feed, nothing)
        hit !== nothing && time() - hit[1] < 300 && return hit[2]
        t0 = time()
        body = HTTP.get(USGS * FEEDS[feed] * ".geojson"; readtimeout = 30, retry = false).body
        doc = JSON3.read(body)
        qs = [(lat = Float64(f.geometry.coordinates[2]), lng = Float64(f.geometry.coordinates[1]), depth = Float64(f.geometry.coordinates[3]),
               mag = Float64(f.properties.mag), place = something(f.properties.place, ""), time = f.properties.time)
              for f in doc.features if f.properties.mag !== nothing]
        Log.info("fetched $(length(qs)) quakes ($feed) from USGS in $(round(Int, 1000 * (time() - t0))) ms")
        CACHE[feed] = (time(), qs)
        qs
    end
end

# Gutenberg-Richter, fitted as described at the top.
function gutenberg_richter(mags)
    binned = round.(mags; digits = 1)
    counts = Dict{Float64,Int}()
    for m in binned
        counts[m] = get(counts, m, 0) + 1
    end
    network_mc = first(argmax(last, collect(counts)))
    mc = max(network_mc, WORLD_MC)
    above = filter(>=(mc - 1e-9), binned)
    n = length(above)
    b = log10(exp(1)) / (mean(above) - (mc - 0.05))
    a = log10(n) + b * mc
    steps = sort(unique(binned))
    cumulative = [(m = m, n = count(>=(m - 1e-9), binned)) for m in steps]
    (; mc, network_mc, b, b_err = b / sqrt(n), a, n, cumulative)
end

function api_quakes(req)
    q = HTTP.queryparams(HTTP.URI(req.target))
    feed = get(q, "feed", "month")
    haskey(FEEDS, feed) || return json((; error = "feed is day, week or month"); status = 400)
    qs = quakes(feed)
    fit = gutenberg_richter([x.mag for x in qs])
    days = feed == "day" ? 1 : feed == "week" ? 7 : 30
    # How often the fit says a quake of at least M happens, per year.
    yearly = [(m = m, per_year = 10^(fit.a - fit.b * m) * 365 / days) for m in (5.0, 6.0, 7.0, 8.0)]
    Log.info("fit $feed: Mc $(fit.mc), b $(round(fit.b; digits = 2)) ± $(round(fit.b_err; digits = 2)) over $(fit.n) quakes")
    json((; feed, days, quakes = qs, fit, yearly))
end

function version()
    times = [mtime(joinpath(d, f)) for (d, _, fs) in walkdir(STATIC) for f in fs]
    "$(STARTED)-$(length(times))-$(maximum(times; init = 0.0))"
end

function serve_static(path)
    rel = path == "/" ? "index.html" : replace(lstrip(path, '/'), r"^static/" => "")
    file = normpath(joinpath(STATIC, rel))
    (startswith(file, STATIC * "/") && isfile(file)) || return json((; error = "not found"); status = 404)
    HTTP.Response(200, ["Content-Type" => get(TYPES, splitext(file)[2], "application/octet-stream"), "Cache-Control" => "no-cache"], read(file))
end

# The page asks with relative paths, so it works at / and behind a prefix
# (Cove's /port/<n>/): the route is the path's last part.
function route(req::HTTP.Request)
    path = HTTP.URI(req.target).path
    endswith(path, "/health") && return json((; ok = true))
    endswith(path, "/__live") && return json((; version = version()))
    endswith(path, "/api/quakes") && return api_quakes(req)
    serve_static(HTTP.URIs.unescapeuri(path))
end

# One log line per request (GET /path 200 3 ms); an error is logged and
# answered 500 with {error}.
function handle(req::HTTP.Request)
    t0 = time()
    res = try
        route(req)
    catch err
        Log.error("$(req.method) $(req.target) failed: $(sprint(showerror, err))")
        json((; error = sprint(showerror, err)); status = 500)
    end
    Log.request(req, res.status, t0)
    res
end

Log.info("__HOST__: Quake Watch serving on 127.0.0.1:$PORT")
HTTP.serve(handle, "127.0.0.1", PORT)
