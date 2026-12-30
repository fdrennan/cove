//! What a new project can start as (operator, 2026-10-24: "Cove should feel
//! like a scientific application launcher ... select something interesting to
//! build, choose the language and framework, and immediately get a working
//! application in the IDE"). One table, read by the selector (ide.rs
//! `kind_chooser`) and by the server that lays the files down (host.rs
//! `create_domain`, through `Way::starter`).
//!
//! Each way is its own app (operator, 2026-10-26: "improve the uniqueness of
//! our projects"): no idea is ported to a second language. A way with no
//! `starter` is shown and cannot be picked.

/// The four worlds the project explorer groups categories into (operator,
/// 2026-10-26: "Organize projects into worlds rather than a flat list ...
/// thematic, not restrictive" - search still crosses them all).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum World {
    Discover,
    Intelligence,
    Create,
    Engineer,
}

/// Each world, in the explorer's order: its name and what it holds.
pub const WORLDS: &[(World, &str, &str)] = &[
    (World::Discover, "Discover", "Genomics, trials, epidemics and the physics of chaos"),
    (World::Intelligence, "Intelligence", "Machine learning, prediction, optimization and text"),
    (World::Create, "Create", "Dashboards, design systems and interactive tools"),
    (World::Engineer, "Engineer", "APIs, services and dependency graphs"),
];

/// One language and framework for a category, and the template that makes it.
pub struct Way {
    pub lang: &'static str,
    pub framework: &'static str,
    /// What you get, in a few words.
    pub app: &'static str,
    /// host.rs `create_domain`'s template id; None = not built yet.
    pub starter: Option<&'static str>,
}

pub struct Category {
    pub title: &'static str,
    /// Which of the four worlds the explorer groups it under.
    pub world: World,
    pub what: &'static str,
    pub ways: &'static [Way],
}

const fn ready(lang: &'static str, framework: &'static str, app: &'static str, starter: &'static str) -> Way {
    Way { lang, framework, app, starter: Some(starter) }
}

/// A way that waits on the stack: what it needs is not built on the n-boxes
/// yet (`app` says what, and the referral that asks for it).
const fn waiting(lang: &'static str, framework: &'static str, app: &'static str) -> Way {
    Way { lang, framework, app, starter: None }
}


/// The template ids create_domain knows. The first three are compiled in by
/// hand (host.rs); every other id is a folder, templates/starters/<id>/,
/// embedded by build.rs (2026-10-25, operator: "expand on the languages
/// available for the projects people can start here ... each language should
/// have many different ones of different themes").
pub const SHINY_CHAOS: &str = "shiny-chaos";
pub const SHINY_BLANK: &str = "shiny-blank";
pub const RUST_APP: &str = "rust";
/// The starter a Cove without ndexr's platform lays for `starter`. The blank
/// Shiny module is a page of the platform's own shell and toolkit (prelude,
/// inputs), which the stand-in for it there (templates/starters/_module) does
/// not carry; the plain Shiny app is the same blank page on its own server.
/// Every other module starter runs there through that stand-in (host.rs
/// app_contract_on).
pub fn off_platform(starter: &str) -> &str {
    match starter {
        SHINY_BLANK => "r-blank-shiny",
        s => s,
    }
}
/// What a person's own site starts as (operator, 2026-10-30): Cove's first
/// decision is what to build, and it is made watching this page change.
pub const NODE_SITE: &str = "node-site";
pub const FOLDER_STARTERS: &[&str] = &[
    NODE_SITE,
    "node-blank",
    "node-blank-react",
    "python-blank-fastapi",
    "python-blank-flask",
    "python-blank-streamlit",
    "julia-blank",
    "rust-blank",
    "rust-blank-wasm",
    "shiny-epidemic",
    "shiny-trial",
    "shiny-genomics",
    "shiny-dashboard",
    "shiny-finance",
    "shiny-signals",
    "shiny-text",
    "shiny-natures-lab",
    "shiny-geyser",
    "shiny-workbench",
    "shiny-feed",
    "node-colorlab",
    "node-orbital",
    "node-canvas",
    "node-dolphin",
    "python-pendulum",
    "python-digits",
    "python-detective",
    "python-outbreak",
    "python-topics",
    "python-cells",
    "python-apiwatch",
    "python-api",
    "python-dashboard",
    "python-ml",
    "julia-patterns",
    "julia-heat",
    "julia-optim",
    "julia-adaptive-trial",
    "julia-api",
    "julia-fractals",
    "julia-finance",
    "rust-api",
    "rust-particles",
    "rust-netwatch",
    "rust-jellyfish",
    "rust-lastsignal",
    "unreal-pixelstream",
    "node-game",
    "python-blank-dash",
    "python-blank-bokeh",
    "python-blank-panel",
    "python-blank-shiny",
    "python-blank-vetiver",
    "python-blank-mcp",
    "python-blank-jupyter",
    "python-blank-quarto",
    "r-blank-plumber",
    "r-blank-vetiver",
    "r-blank-rmarkdown",
    "r-blank-interactive",
    "r-blank-shiny",
    "python-chaos-dash",
    "r-map-ambulance",
    "python-map-wind",
    "node-map-routes",
    "julia-map-quakes",
    "r-blank-shiny-box",
    "r-blank-quarto",
    "r-quarto-slides",
    "r-inlet-ide",
    "ide-vscode",
    "r-inlet-source",
    "node-effect-ui",
    "html-blank",
];

pub const CATEGORIES: &[Category] = &[
    Category {
        title: "Interactive Science",
        world: World::Discover,
        what: "Simulations, reactive charts and experiments you steer with a slider.",
        ways: &[
            ready("R", "Shiny", "Chaos Lab: the Lorenz system in base R, two runs parting live", SHINY_CHAOS),
            ready("Rust", "egui, browser and desktop", "Chaos Lab: the same equations in Rust, every frame", RUST_APP),
            ready("Python", "Dash and NumPy", "Chaos Lab: the same equations in NumPy, each frame appended to a Plotly chart", "python-chaos-dash"),
            ready("Python", "FastAPI and SciPy", "Double Pendulum Lab: a fan of pendulums a hair apart, their divergence measured, energy kept honest", "python-pendulum"),
            ready("React", "React and Node", "Orbital: the real Solar System from JPL's orbital elements - scrub through dates, find the next Mars opposition", "node-orbital"),
            ready("Rust", "tiny_http and rayon", "Particle Universe: thousands of bodies pulling on each other across every core - galaxies collide, energy kept honest", "rust-particles"),
            ready("Julia", "HTTP.jl and canvas", "Heat Lab: paint heaters, chillers and walls on a plate and watch heat spread, checked against the 2αt law", "julia-heat"),
        ],
    },
    Category {
        title: "Epidemics & Populations",
        world: World::Discover,
        what: "How an outbreak spreads, peaks and fades, and what vaccination changes.",
        ways: &[
            ready("R", "Shiny", "Epidemic Lab: an SIR model with R0, recovery and vaccination", "shiny-epidemic"),
            ready("Python", "FastAPI and SciPy", "Outbreak Simulator: 2,000 people on a map, households and hubs; close schools, distance, vaccinate, test mid-run", "python-outbreak"),
        ],
    },
    // Maps across industries (operator, 2026-11-28: "cove needs map based
    // default projects too, trying to incorporate many industries"): each in
    // a different framework, all on one layout - the map filling the window,
    // the controls in a card that folds to its title.
    Category {
        title: "Maps & Places",
        world: World::Discover,
        what: "Where things are and what follows from it: ambulances, wind farms, deliveries, earthquakes and outbreaks on a live map.",
        ways: &[
            ready("R", "Shiny and leaflet", "Ambulance Reach: place stations across a city of 6,000 households and see who an ambulance reaches in 8 minutes - healthcare", "r-map-ambulance"),
            ready("Python", "Streamlit and pydeck", "Wind Farm Siting: turbines on a panhandle wind field, Weibull winds through a power curve to energy, homes and CO₂ - energy", "python-map-wind"),
            ready("Node", "Node.js and Leaflet", "Delivery Routes: one van through London's stops, nearest neighbour then 2-opt, and when it needs a second van - logistics", "node-map-routes"),
            ready("Julia", "HTTP.jl and Leaflet", "Quake Watch: the world's earthquakes live from USGS, Gutenberg-Richter fitted, how often a big one comes - geoscience and insurance", "julia-map-quakes"),
            ready("Python", "FastAPI and SciPy", "Outbreak Simulator: 2,000 people on a map, households and hubs; close schools, distance, vaccinate, test mid-run - public health", "python-outbreak"),
        ],
    },
    Category {
        title: "Clinical Trials & Statistics",
        world: World::Discover,
        what: "Simulated trials: power, sample size and what p-values really do.",
        ways: &[
            ready("R", "Shiny", "Trial Simulator: power against sample size, effect estimates, p-values", "shiny-trial"),
            ready("Julia", "HTTP.jl and Distributions.jl", "Adaptive Trial Designer: Bayesian response-adaptive arms against a fixed design, thousands of trials on every core", "julia-adaptive-trial"),
        ],
    },
    Category {
        title: "Statistical Exploration",
        world: World::Discover,
        what: "Data turned over by hand: densities, mixtures, models, and what they predict.",
        ways: &[
            ready("R", "Shiny", "Geyser Laboratory: Old Faithful's eruptions - a density whose bandwidth you drag, a mixture fitted by EM you step through, the next eruption predicted", "shiny-geyser"),
            ready("R", "Shiny", "Model Workbench: build regression formulas term by term on R's datasets - lm/glm fits, diagnostics, added-variable plots, AIC/anova/cross-validated comparison", "shiny-workbench"),
        ],
    },
    Category {
        title: "Genomics",
        world: World::Discover,
        what: "Gene expression between two groups: tests, corrections, volcano and MA plots.",
        ways: &[
            ready("R", "Shiny", "Expression Explorer: per-gene tests with BH, a clickable volcano plot", "shiny-genomics"),
            ready("R", "Shiny", "Nature's Laboratory: genetic variants as natural drug trials - knockouts, ancestry, a variant read as a trial, the drug pipeline", "shiny-natures-lab"),
            ready("Python", "FastAPI and scikit-learn", "Cell Atlas: single-cell RNA-seq from QC to clusters and marker genes, scored against the truth", "python-cells"),
        ],
    },
    Category {
        title: "Machine Learning",
        world: World::Intelligence,
        what: "Models learning a boundary between classes, and how well they generalise.",
        ways: &[
            ready("Python", "FastAPI and scikit-learn", "ML Playground: five models on moons, circles and blobs", "python-ml"),
            ready("Python", "FastAPI and scikit-learn", "Digit Lab: draw a digit, three models read it live with their confidence and the 8x8 they saw", "python-digits"),
        ],
    },
    Category {
        title: "Data Exploration",
        world: World::Intelligence,
        what: "A table you have never seen, read for you: its columns, correlations, outliers and surprises.",
        ways: &[
            ready("Python", "FastAPI and pandas", "Dataset Detective: four classic datasets explored - correlations, outliers, Simpson's paradox, found for you", "python-detective"),
        ],
    },
    Category {
        title: "Optimization",
        world: World::Intelligence,
        what: "Finding the lowest point of a landscape, and how differently each method gets there.",
        ways: &[
            ready("Julia", "HTTP.jl, Optim and ForwardDiff", "Optimizer Race: six methods race to the minimum from where you click, derivatives by automatic differentiation", "julia-optim"),
        ],
    },
    Category {
        title: "Fractals & Complex Systems",
        world: World::Discover,
        what: "Simple rules, intricate results: fractal sets and self-organising patterns.",
        ways: &[
            ready("Julia", "HTTP.jl and canvas", "Fractal Explorer: Mandelbrot and Julia sets on every core", "julia-fractals"),
            ready("Julia", "HTTP.jl and canvas", "Pattern Lab: Gray-Scott reaction-diffusion on every core - spots, coral, worms, mazes; paint new chemical", "julia-patterns"),
        ],
    },
    Category {
        title: "Finance & Monte Carlo",
        world: World::Intelligence,
        what: "Random price paths, option prices by simulation and by formula.",
        ways: &[
            ready("R", "Shiny", "Monte Carlo Pricer: paths, Black-Scholes, convergence", "shiny-finance"),
            ready("Julia", "HTTP.jl and canvas", "Monte Carlo Pricer: millions of paths on every core, against Black-Scholes", "julia-finance"),
        ],
    },
    Category {
        title: "Signals & Fourier",
        world: World::Discover,
        what: "Build a signal from waves and noise, see its spectrum, filter it.",
        ways: &[
            ready("R", "Shiny", "Fourier Lab: components, FFT spectrum, a low-pass filter", "shiny-signals"),
        ],
    },
    Category {
        title: "Text Analysis",
        world: World::Intelligence,
        what: "Words, frequencies and sentences in a passage, counted and drawn.",
        ways: &[
            ready("R", "Shiny", "Text Lab: word frequencies, sentence lengths, readability", "shiny-text"),
            ready("Python", "FastAPI and scikit-learn", "Topic Map: NMF and LDA topics over 91 abstracts, a map of documents, more-like-this and paste-your-own", "python-topics"),
        ],
    },
    Category {
        title: "Website",
        world: World::Create,
        what: "A site of your own, live from the first second: say what it should be and watch it change.",
        ways: &[
            ready("React", "React and Node", "Your site: a React page with moving dunes, nothing to compile, every save on screen at once", NODE_SITE),
            ready("HTML", "HTML, CSS and JavaScript", "Your site in plain HTML, CSS and JavaScript: no framework, the files run as written", "html-blank"),
        ],
    },
    // Every framework Cove marks, from nothing (operator, 2026-10-30: "a blank slate
    // project for all languages and frameworks ... fast loading and iteration"): one
    // page, a health check, and a save that shows without pressing anything.
    Category {
        title: "Blank",
        world: World::Create,
        what: "Nothing but a running page, in the language you want. Every save shows at once.",
        ways: &[
            ready("React", "React and Node", "A React page, nothing to compile", "node-blank-react"),
            ready("Node", "Node.js", "A page and a table of routes, no npm", "node-blank"),
            ready("HTML", "HTML, CSS and JavaScript", "Vanilla: a page, a stylesheet and a script, no framework and nothing to compile", "html-blank"),
            // Effect UI (operator, 2026-11-27, IMG_8989): Effect and the Elm
            // Architecture. Its preview is not on npm, so a pinned snapshot is
            // vendored and the page's import map resolves the package names.
            ready("TypeScript", "Effect UI", "Components as Schemas and pure functions, effects as values: a live meter on a Subscription, a log on a Query, saved by a Command", "node-effect-ui"),
            ready("Python", "FastAPI", "A page and a route, reloads on save, /docs included", "python-blank-fastapi"),
            ready("Python", "Flask", "A page and a route, reloads on save", "python-blank-flask"),
            ready("Python", "Streamlit", "One script, reruns on save", "python-blank-streamlit"),
            // Shiny three ways (operator, 2026-11-17: "a) module b) shiny
            // (traditional) c) shiny (box)"): a module the platform serves,
            // app.R on its own server, or box modules on its own server.
            ready("R", "Shiny module", "A module.r the ndexr platform serves - one heading and the site's shell, live on save", SHINY_BLANK),
            ready("R", "Shiny", "app.R with ui and server, served by shiny::runApp - a slider and a plot", "r-blank-shiny"),
            ready("R", "Shiny with box", "one site that holds many apps: app.R, then src/ with css, js and r/apps and r/packages, each a box module", "r-blank-shiny-box"),
            ready("Julia", "HTTP.jl", "A page and a handler, restarts on save", "julia-blank"),
            ready("Rust", "tiny_http", "A page and a handler; pages show on save, code after .cove/build.sh", "rust-blank"),
            ready("Rust", "WebAssembly, no bindgen", "Rust in the browser, called from a page", "rust-blank-wasm"),
            // Every framework Posit Connect publishes is a Cove starter, once
            // its packages are built for every box (operator, 2026-11-07).
            ready("Python", "Dash", "A page with a slider and a Plotly chart, reloads on save", "python-blank-dash"),
            ready("Python", "Bokeh", "A Bokeh server app: a slider and a plot, reloads on save", "python-blank-bokeh"),
            ready("Python", "Panel", "A Panel app: a slider bound to a function, reloads on save", "python-blank-panel"),
            ready("R", "Plumber", "An API from annotated R functions, docs at /__docs__/, restarts on save", "r-blank-plumber"),
            ready("R", "vetiver and Plumber", "A fitted model served as an API: /predict, /metadata, /ping and docs", "r-blank-vetiver"),
            ready("Python", "MCP over FastAPI", "An MCP server: tools an AI agent calls at /mcp, reloads on save", "python-blank-mcp"),
            ready("Python", "Shiny for Python", "A Shiny app in Python: a slider and text that follows it, reloads on save", "python-blank-shiny"),
            waiting("Python", "Gradio", "Waits on the stack: gradio is not in its Python sets yet (#755 to ndexr.ndexr.io)"),
            ready("Python", "vetiver for Python", "A fitted model served as an API: /predict, /metadata, /ping and docs", "python-blank-vetiver"),
        ],
    },
    Category {
        title: "Reports & Notebooks",
        world: World::Create,
        what: "Documents and slide decks that run their code - R Markdown, Quarto and Jupyter - published as pages. Every save renders again.",
        ways: &[
            ready("R", "R Markdown", "A report with parameters from the address (?points=1000&seed=7)", "r-blank-rmarkdown"),
            ready("R", "R Markdown, runtime: shiny", "An interactive document: prose and code with live inputs", "r-blank-interactive"),
            ready("R", "Quarto", "A Quarto document with R, rendered again on every save", "r-blank-quarto"),
            // A deck to present from (operator, 2026-12-10: "a slide deck ...
            // something slide based in quarto to start as a template project").
            ready("R", "Quarto slides", "A Reveal.js slide deck: a slide per heading, speaker notes, code and figures from R, reloads on every save", "r-quarto-slides"),
            ready("Python", "Quarto", "A Quarto document with Python, rendered again on every save", "python-blank-quarto"),
            ready("Python", "Jupyter notebook", "A notebook published as a page; every save runs it again", "python-blank-jupyter"),
            waiting("Python", "Voilà", "Waits on the stack: its Python install lacks Jupyter's page templates (#753 to ndexr.ndexr.io)"),
        ],
    },
    Category {
        title: "Design & Color",
        world: World::Create,
        what: "Colour as science: perceptual spaces, palettes, contrast and how others see them.",
        ways: &[
            ready("React", "React and Node", "Color Laboratory: OKLCH palettes and gradients, WCAG and APCA contrast, colour-blindness simulation, a live themed mock-up", "node-colorlab"),
        ],
    },
    Category {
        title: "Productivity & Collaboration",
        world: World::Create,
        what: "Tools for the work around the science: boards, plans and live shared state.",
        ways: &[
            ready("React", "React and Node", "Project Canvas: a lab's task board - drag cards between stages, checklists, a burndown, every open tab in sync", "node-canvas"),
            ready("R", "Shiny", "Lab Network: a team feed laid out like the professional networks - notifications with unread counts, Jobs · My posts · Mentions, a profile card, search and posting", "shiny-feed"),
        ],
    },
    Category {
        title: "Games & Play",
        world: World::Create,
        what: "Games for a phone or a keyboard, each with a score board the site's players share.",
        ways: &[
            ready("TypeScript", "PixiJS, React for menus", "Swarm: a template for fast 2D browser games - thousands of drones in a fixed-step simulation, drawn by PixiJS between steps, React only for menus and the HUD", "node-game"),
            ready("Rust", "WebAssembly, no bindgen", "Last Signal: survivors against the machines - salvage by day, hold the Haven by night, push back the Grid, hack their machines and burn out the AI Cores; every rule in Rust", "rust-lastsignal"),
            ready("React", "React and Node", "Dolphin Jump: leap out of the waves for stars, dodge jellyfish, build combos", "node-dolphin"),
            ready("Rust", "WebAssembly, no bindgen", "Jellyfish Drift: pulse through coral gaps for pearls - the physics in Rust, compiled to WebAssembly", "rust-jellyfish"),
            ready("C++", "Unreal Engine 5, Pixel Streaming", "Unreal Sandbox: a C++ Unreal Engine 5 scene played in the browser, rendered on this machine's GPU - needs Unreal installed and an NVIDIA GPU", "unreal-pixelstream"),
        ],
    },
    // Your own IDE (operator, 2026-11-07: "take inlet and modify it to their
    // wishes like a custom ide starter"): Inlet from the stack, run as the
    // person's site, with its look and behaviour as files in the project.
    Category {
        title: "Your Own IDE",
        world: World::Engineer,
        what: "An IDE that is yours to reshape: its themes, keys, snippets and defaults are files in the project, and its patches a command away.",
        ways: &[
            ready("R", "Inlet, the RStudio fork", "My Inlet: ndexr's RStudio fork as your own site - themes, keybindings, snippets and preferences in config/; recipe.sh and rebuild.sh patch and rebuild Inlet alone with EasyBuild, every dependency from the stack; owner-only", "r-inlet-ide"),
            ready("R", "Inlet from source", "Inlet from source: RStudio's open-source code as a git repository - upstream, Inlet's patches as commits, and your branch; edit RStudio itself, then rebuild.sh makes your commits into patches and builds it with the stack's EasyBuild; owner-only", "r-inlet-source"),
            ready("VS Code", "code-server", "My VS Code: VS Code in the browser as your own site, with the stack's R, Python and Quarto extensions - settings, keybindings and snippets in config/; recipe.sh and rebuild.sh patch and rebuild it alone with EasyBuild; owner-only", "ide-vscode"),
        ],
    },
    Category {
        title: "Dependency Explorer",
        world: World::Engineer,
        what: "Software, the packages it needs and where each came from, as a graph.",
        ways: &[
            ready("Rust", "egui, browser and desktop", "Dependency Universe: the ndexr stack's catalog as an atlas (the starter's second tab)", RUST_APP),
        ],
    },
    Category {
        title: "Dashboard",
        world: World::Create,
        what: "Metrics, live data, monitoring and research results.",
        ways: &[
            ready("R", "Shiny", "Machine Dashboard: load, memory and the R session, live", "shiny-dashboard"),
            ready("Python", "FastAPI and psutil", "System Dashboard: cores, memory, disk and network, live", "python-dashboard"),
            ready("Rust", "tiny_http", "Network Observatory: throughput, TCP states, listening ports and latency probes, read straight from /proc by Rust", "rust-netwatch"),
        ],
    },
    Category {
        title: "Web Service & API",
        world: World::Engineer,
        what: "Endpoints and calculation engines other programs call.",
        ways: &[
            ready("Python", "FastAPI", "Scientific API: statistics, fits, distributions and ODEs, with /docs", "python-api"),
            ready("Python", "FastAPI, pydantic and asyncio", "API Observatory: a service that watches itself - live p50/p95/p99, error rates, a load generator, contract checks", "python-apiwatch"),
            ready("Rust", "tiny_http", "Scientific API: statistics, fits, primes and Lorenz, fast", "rust-api"),
            ready("Julia", "HTTP.jl", "Scientific API: statistics, distributions, fits and ODEs", "julia-api"),
        ],
    },
];

#[cfg(test)]
/// What a project needs from the ndexr stack, from its app.env's APP_NEEDS:
/// `(kind, name)` for each `python:<PyPI name>`, `r:<package>`,
/// `julia:<package>` or `module:<EasyBuild name>` (operator, 2026-11-07: "if
/// a project is going to be supported we need to make sure its packages and
/// supporting software are in cvmfs and deployed through the n boxes and
/// ndexr.ndexr and easybuild"). The language sets' manifests
/// (ndexr.ndexr.io, stack-kit/manifest/manifests) and the EasyBuild suite are
/// where each must be; host.rs tests hold every starter to it, and each
/// language's env.sh refuses to start without them.
pub fn needs(app_env: &str) -> Vec<(&str, &str)> {
    let line = app_env.lines().find_map(|l| l.trim().strip_prefix("APP_NEEDS=")).unwrap_or("");
    line.trim_matches(|c| c == '"' || c == '\'').split_whitespace().filter_map(|w| w.split_once(':')).collect()
}

/// How many ways of a category can be created today.
/// The same experiment in other languages and frameworks: every ready way,
/// in any category, whose app has `way`'s name (the words before its colon -
/// "Chaos Lab", "Monte Carlo Pricer", "Scientific API"), other than `way`.
/// The picker names them, so a person sees one piece of science across the
/// frameworks it is written in, and can pick the one they know.
pub fn twins(way: &Way) -> Vec<&'static Way> {
    let name = |w: &Way| w.app.split(':').next().unwrap_or(w.app).trim().to_owned();
    let mine = name(way);
    let mut out: Vec<&'static Way> = Vec::new();
    for w in CATEGORIES.iter().flat_map(|c| c.ways.iter()) {
        let other = (w.lang, w.framework) != (way.lang, way.framework);
        if w.starter.is_some() && other && w.app.contains(':') && name(w) == mine && !out.iter().any(|o| (o.lang, o.framework) == (w.lang, w.framework)) {
            out.push(w);
        }
    }
    out
}

pub fn ready_count(c: &Category) -> usize {
    c.ways.iter().filter(|w| w.starter.is_some()).count()
}

/// Points of the Lorenz attractor (x, z), for the Interactive Science card's
/// picture: the same equations the Chaos Lab starters solve.
pub fn lorenz_sketch(n: usize) -> Vec<(f32, f32)> {
    let (s, r, b, h) = (10.0f64, 28.0f64, 8.0f64 / 3.0, 0.01f64);
    let (mut x, mut y, mut z) = (1.0f64, 1.0f64, 1.0f64);
    let mut out = Vec::with_capacity(n);
    for i in 0..(n + 200) {
        let (dx, dy, dz) = (s * (y - x), x * (r - z) - y, x * y - b * z);
        x += dx * h;
        y += dy * h;
        z += dz * h;
        if i >= 200 {
            out.push((x as f32, z as f32));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaos_lab_names_its_twins_in_other_frameworks() {
        let shiny = CATEGORIES[0].ways.iter().find(|w| w.starter == Some(SHINY_CHAOS)).unwrap();
        let found: Vec<(&str, &str)> = twins(shiny).iter().map(|w| (w.lang, w.framework)).collect();
        assert_eq!(found, [("Rust", "egui, browser and desktop"), ("Python", "Dash and NumPy")]);
        // A blank page has no name before a colon: no twins.
        let blank = CATEGORIES.iter().flat_map(|c| c.ways.iter()).find(|w| w.starter == Some("python-blank-flask")).unwrap();
        assert!(twins(blank).is_empty());
    }

    #[test]
    fn every_ready_way_names_a_template_create_domain_knows() {
        for c in CATEGORIES {
            for w in c.ways {
                if let Some(s) = w.starter {
                    assert!([SHINY_CHAOS, SHINY_BLANK, RUST_APP].contains(&s) || FOLDER_STARTERS.contains(&s), "{} / {} {}: {s}", c.title, w.lang, w.framework);
                }
            }
        }
        assert!(CATEGORIES.iter().filter(|c| ready_count(c) > 0).count() >= 3);
        // Every world holds something that can be made today.
        for (w, name, _) in WORLDS {
            assert!(CATEGORIES.iter().any(|c| c.world == *w && ready_count(c) > 0), "world {name} is empty");
        }
    }

    #[test]
    fn needs_read_from_app_env() {
        let env = "APP_LANGUAGE=r\n# What it needs\nAPP_NEEDS=\"r:plumber module:Pandoc python:scikit-learn\"\n";
        assert_eq!(needs(env), [("r", "plumber"), ("module", "Pandoc"), ("python", "scikit-learn")]);
        assert!(needs("APP_LANGUAGE=r\nAPP_NEEDS=\"\"\n").is_empty());
        assert!(needs("APP_LANGUAGE=r\n").is_empty());
    }

    #[test]
    fn the_sketch_stays_on_the_attractor() {
        let p = lorenz_sketch(1500);
        assert_eq!(p.len(), 1500);
        assert!(p.iter().all(|(x, z)| x.abs() < 30.0 && *z > 0.0 && *z < 60.0), "left the attractor");
    }
}
