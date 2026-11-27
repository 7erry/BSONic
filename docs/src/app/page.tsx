import Link from "next/link";
import { FiArrowRight, FiArrowUpRight, FiBox, FiCode, FiGithub, FiLayers, FiTerminal } from "react-icons/fi";
import { EngineComparison } from "@/components/EngineComparison";
import "./landing.css";

const guides = [
   { href: "/docs/getting-started", title: "Getting started", text: "Install Redis2Mongo and connect your first client.", icon: FiTerminal },
   { href: "/docs/docker", title: "Docker deployment", text: "Run a container and persist your data.", icon: FiBox },
   { href: "/docs/commands-strings", title: "Command reference", text: "Look up commands and their arguments.", icon: FiCode },
   { href: "/docs/architecture", title: "Architecture", text: "Explore storage, concurrency, and isolation.", icon: FiLayers },
];

export default function HomePage() {
   return (
      <main className="landing">
         <div className="landing-mast">
            <section className="landing-hero landing-wrap">
               <div className="landing-lead">
                  <Link className="landing-version" href="/docs/changelog-0-6-0"><i aria-hidden="true" />Redis2Mongo v0.6.0 <FiArrowUpRight /></Link>
                  <h1>In-memory database<br /><span>built in Rust.</span></h1>
                  <p>Use a Redis client for the in-memory store, or a MongoDB driver against the Atlas cache proxy.</p>
                  <div className="landing-actions">
                     <Link className="landing-primary" href="/docs/getting-started">Get started <FiArrowRight /></Link>
                     <Link className="landing-secondary" href="#benchmarks">Go benchmarks</Link>
                  </div>
               </div>
               <svg className="landing-illustration" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 560 410" fill="none" role="img" aria-label="Engine layers">
                  <defs>
                     <linearGradient id="top" x1="112" y1="105" x2="435" y2="221" gradientUnits="userSpaceOnUse"><stop stopColor="#324675"/><stop offset=".48" stopColor="#192e58"/><stop offset="1" stopColor="#26556f"/></linearGradient>
                     <linearGradient id="rim"><stop stopColor="#738afa"/><stop offset=".5" stopColor="#4561a4"/><stop offset="1" stopColor="#71def4"/></linearGradient>
                     <linearGradient id="left"><stop stopColor="#2c3c6b"/><stop offset="1" stopColor="#182f53"/></linearGradient>
                     <linearGradient id="right"><stop stopColor="#0d203c"/><stop offset="1" stopColor="#224b63"/></linearGradient>
                     <linearGradient id="chip" x2="1" y2="1"><stop stopColor="#8589ff"/><stop offset="1" stopColor="#6ce7ef"/></linearGradient>
                     <pattern id="grid" width="36" height="18" patternUnits="userSpaceOnUse"><path d="m0 0 36 18m0-18L0 18" stroke="#93b8ea" strokeOpacity=".28" strokeWidth=".8"/></pattern>
                     <pattern id="pins" width="12" height="6" patternUnits="userSpaceOnUse"><path d="M1 0v4" stroke="#9aa8fb" strokeOpacity=".7" strokeWidth="2"/></pattern>
                     <g id="plate">
                        <path d="m100 149 180 90v14l-180-90Z" fill="url(#left)" stroke="#53628f"/>
                        <path d="m280 239 180-90v14l-180 90Z" fill="url(#right)" stroke="#375b75"/>
                        <path d="m100 149 180-90 180 90-180 90Z" fill="url(#top)" stroke="url(#rim)" strokeWidth="1.5"/>
                        <path d="m109 149 171-85.5L451 149l-171 85.5Z" fill="url(#grid)" stroke="#a1c7fd" strokeOpacity=".3"/>
                        <path d="m111 157 159 79.5v6L111 163Z" fill="url(#pins)"/>
                        <path d="m302 234 30-15m12-6 14-7m63-31 26-13" stroke="#78daed" strokeWidth="2"/>
                     </g>
                  </defs>
                  <g stroke="#6086b2" strokeWidth="1" opacity=".5">
                     <path d="m17 266 39-20 35 17 52-26m-121 53 72-36 32 16 33-17m-95 72 67-33 34 17 53-26m-43 85 63-31 24 12 35-17m24 21 51-25 35 17 64-32m-60-37 60 30 61-30m-76-26 32 16 44-22m-50-18 33-16m-395-88-37-19-33 17m97-8-50-25 33-17m321 80 34-17 38 19 32-16"/>
                     <path d="m140 304 140 70 180-90" strokeDasharray="2 5"/>
                  </g>
                  <g fill="#83cae5"><circle cx="17" cy="266" r="2.5"/><circle cx="64" cy="325" r="2.5"/><circle cx="532" cy="275" r="2.5"/><circle cx="175" cy="368" r="2.5"/><circle cx="511" cy="232" r="2.5"/></g>
                  <g stroke="#8099dc" strokeDasharray="3 5" opacity=".65"><path d="M100 149v100m180-10v100m180-190v100m-180-190v100"/></g>
                  <use href="#plate" y="98"/><use href="#plate" y="49"/><use href="#plate"/>
                  <g transform="matrix(1 .5 -1 .5 280 59)">
                     <path d="M20 50h36v9H28v16h-8Zm102 73h34v8h-26v24h-8Z" fill="#6ad8e7" opacity=".8"/>
                     <path d="M17 116h29v9H17Zm112-84h32v8h-32Z" fill="#a5a2ff" opacity=".85"/>
                     <rect x="47" y="47" width="86" height="86" rx="8" fill="#142643" stroke="url(#rim)" strokeWidth="2.5"/>
                     <rect x="53" y="53" width="74" height="74" rx="5" fill="#213450" stroke="#527493"/>
                     <path d="M71 68h41v9H81v10h24v9H81v17H71Z" fill="url(#chip)"/>
                     <g fill="#a9c7e4"><circle cx="60" cy="60" r="1.6"/><circle cx="120" cy="60" r="1.6"/><circle cx="60" cy="120" r="1.6"/><circle cx="120" cy="120" r="1.6"/></g>
                  </g>
               </svg>
            </section>
         </div>
         <div className="landing-wrap">
            <EngineComparison />
            <section className="landing-native" aria-labelledby="native-title">
               <h2 id="native-title">Redis2Mongo with 12 workers</h2>
               <dl>
                  <div><dt>Pipelined GET / sec</dt><dd>49.75<span>M</span></dd></div>
                  <div><dt>Pipelined SET / sec</dt><dd>44.27<span>M</span></dd></div>
                  <div><dt>Peak server RSS</dt><dd>1,096<span> MiB</span></dd></div>
               </dl>
            </section>
            <div className="landing-resources">
               <section className="landing-start" aria-labelledby="start-title">
                  <h2 id="start-title">Run locally</h2>
                  <div className="landing-terminal">
                     <div><FiTerminal aria-hidden="true" /> Terminal</div>
                     <pre tabIndex={0} aria-label="Docker quick start commands"><code><span>$</span> docker run -d -p 127.0.0.1:8000:8000 rana718/redis2mongo:latest{"\n"}<span>$</span> redis-cli -p 8000 SET hello world{"\n"}<b>OK</b>{"\n"}<span>$</span> redis-cli -p 8000 GET hello{"\n"}<b>"world"</b></code></pre>
                  </div>
               </section>
               <section className="landing-guides" aria-label="Documentation guides">
                  {guides.map(({ href, title, text, icon: Icon }) => <Link key={href} href={href}><Icon aria-hidden="true" /><div><h3>{title}</h3><p>{text}</p></div><FiArrowUpRight aria-hidden="true" /></Link>)}
               </section>
            </div>
            <footer className="landing-footer"><span>Redis2Mongo</span><a className="landing-text-link" href="https://github.com/7erry/Redis2Mongo"><FiGithub /> GitHub</a></footer>
         </div>
      </main>
   );
}
