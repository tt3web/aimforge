import type { CoverKey } from "@/schemas";
import { t } from "@/i18n";

/**
 * Six hand-built cover compositions (640×360). Each title gets its own world,
 * palette and typographic voice so the catalog reads like a real library rather
 * than recoloured placeholders. Pure SVG — crisp at any density, no bitmaps.
 */
export function GameCover({ cover, className }: { cover: CoverKey; className?: string }) {
  switch (cover) {
    case "kestrel":
      return <KestrelCover className={className} />;
    case "hollow":
      return <HollowCover className={className} />;
    case "onyx":
      return <OnyxCover className={className} />;
    case "nightfall":
      return <NightfallCover className={className} />;
    case "steel":
      return <SteelCover className={className} />;
    case "range9":
      return <Range9Cover className={className} />;
  }
}

interface CoverProps {
  className?: string;
}

const textBase = { fontFamily: "Inter Variable, Inter, sans-serif" } as const;

function KestrelCover({ className }: CoverProps) {
  return (
    <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" className={className} role="img" aria-label={t("shell.cover.kestrel")}>
      <defs>
        <linearGradient id="kes-bg" x1="0" y1="0" x2="0.9" y2="1">
          <stop offset="0" stopColor="#07131f" />
          <stop offset="0.55" stopColor="#0c2a3b" />
          <stop offset="1" stopColor="#040b12" />
        </linearGradient>
        <radialGradient id="kes-glow" cx="0.78" cy="0.25" r="0.6">
          <stop offset="0" stopColor="#5fe4ff" stopOpacity="0.5" />
          <stop offset="0.5" stopColor="#1c8fb5" stopOpacity="0.16" />
          <stop offset="1" stopColor="#000000" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="kes-wing" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#eafcff" />
          <stop offset="0.55" stopColor="#7fdcf5" />
          <stop offset="1" stopColor="#1f7c9c" />
        </linearGradient>
        <linearGradient id="kes-shade" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0.45" stopColor="#040b12" stopOpacity="0" />
          <stop offset="1" stopColor="#02070c" stopOpacity="0.94" />
        </linearGradient>
        <linearGradient id="kes-ridge" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#1b4d63" />
          <stop offset="1" stopColor="#04121c" />
        </linearGradient>
      </defs>
      <rect width="640" height="360" fill="url(#kes-bg)" />
      <rect width="640" height="360" fill="url(#kes-glow)" />
      {/* aurora beam */}
      <path d="M340 -20 L640 130 L640 40 L470 -20 Z" fill="#7fe7ff" opacity="0.08" />
      <path d="M400 -20 L640 96 L640 60 L470 -20 Z" fill="#a5f3ff" opacity="0.1" />
      {/* ridge lines */}
      <path d="M0 300 L120 236 L210 280 L320 214 L430 276 L540 228 L640 268 L640 360 L0 360 Z" fill="url(#kes-ridge)" />
      <path d="M0 322 L150 268 L260 306 L380 252 L500 300 L640 250 L640 360 L0 360 Z" fill="#030c13" opacity="0.9" />
      {/* kestrel wing emblem: three swept blades */}
      <g transform="translate(432 148) rotate(-8)">
        <path d="M0 44 L108 -34 L72 12 L30 44 Z" fill="url(#kes-wing)" />
        <path d="M-6 66 L136 -2 L96 42 L18 70 Z" fill="url(#kes-wing)" opacity="0.82" />
        <path d="M12 90 L160 30 L118 66 L34 92 Z" fill="url(#kes-wing)" opacity="0.55" />
        <path d="M-34 22 L-10 48 L-34 54 Z" fill="#8fe9ff" opacity="0.8" />
        <circle cx="118" cy="72" r="3" fill="#c9f7ff" />
      </g>
      {/* reticle ticks */}
      <g stroke="#9feaff" strokeWidth="1" opacity="0.45">
        <path d="M404 36 h18 M413 27 v18" />
        <path d="M596 300 h14 M603 293 v14" />
      </g>
      <rect width="640" height="360" fill="url(#kes-shade)" />
    </svg>
  );
}

function HollowCover({ className }: CoverProps) {
  return (
    <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" className={className} role="img" aria-label={t("shell.cover.hollow")}>
      <defs>
        <linearGradient id="hol-bg" x1="0" y1="0" x2="0.6" y2="1">
          <stop offset="0" stopColor="#0a0714" />
          <stop offset="0.6" stopColor="#120a24" />
          <stop offset="1" stopColor="#05040a" />
        </linearGradient>
        <radialGradient id="hol-glow" cx="0.72" cy="0.42" r="0.55">
          <stop offset="0" stopColor="#b7ff3c" stopOpacity="0.35" />
          <stop offset="0.45" stopColor="#7c5cff" stopOpacity="0.18" />
          <stop offset="1" stopColor="#000000" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="hol-floor" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#c6ff4a" stopOpacity="0.5" />
          <stop offset="1" stopColor="#7c5cff" stopOpacity="0" />
        </linearGradient>
        <linearGradient id="hol-ring" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#d4ff5e" />
          <stop offset="0.6" stopColor="#7c5cff" />
          <stop offset="1" stopColor="#22d3ee" />
        </linearGradient>
        <linearGradient id="hol-shade" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0.42" stopColor="#05040a" stopOpacity="0" />
          <stop offset="1" stopColor="#04030a" stopOpacity="0.95" />
        </linearGradient>
      </defs>
      <rect width="640" height="360" fill="url(#hol-bg)" />
      <rect width="640" height="360" fill="url(#hol-glow)" />
      {/* concentric vector rings */}
      <g transform="translate(462 158)">
        <circle r="118" fill="none" stroke="url(#hol-ring)" strokeWidth="1.4" opacity="0.55" />
        <circle r="92" fill="none" stroke="#d4ff5e" strokeWidth="1" strokeDasharray="3 7" opacity="0.7" />
        <circle r="66" fill="#07060e" stroke="url(#hol-ring)" strokeWidth="3" />
        <circle r="40" fill="none" stroke="#7c5cff" strokeWidth="2" opacity="0.8" />
        <circle r="22" fill="#d4ff5e" opacity="0.9" />
        <path d="M-150 0 H150 M0 -150 V150" stroke="#d4ff5e" strokeWidth="1" opacity="0.32" />
        <path d="M-118 0 l14 -6 v12 Z" fill="#d4ff5e" />
        {/* vector arrows */}
        <path d="M96 -96 L150 -150 M150 -150 l-22 2 M150 -150 l-2 22" stroke="#22d3ee" strokeWidth="2.2" fill="none" strokeLinecap="round" />
        <path d="M-108 68 L-158 118 M-158 118 l24 -3 M-158 118 l3 -24" stroke="#7c5cff" strokeWidth="2.2" fill="none" strokeLinecap="round" strokeLinejoin="round" />
      </g>
      {/* perspective floor grid */}
      <g stroke="url(#hol-floor)" strokeWidth="1" opacity="0.5">
        <path d="M0 322 L640 322" />
        <path d="M0 344 L640 344" />
        <path d="M-60 360 L250 318" />
        <path d="M120 360 L330 318" />
        <path d="M300 360 L410 318" />
        <path d="M480 360 L490 318" />
        <path d="M640 360 L580 318" />
      </g>
      <rect width="640" height="360" fill="url(#hol-shade)" />
    </svg>
  );
}

function OnyxCover({ className }: CoverProps) {
  return (
    <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" className={className} role="img" aria-label={t("shell.cover.onyx")}>
      <defs>
        <linearGradient id="ony-bg" x1="0.1" y1="0" x2="0.9" y2="1">
          <stop offset="0" stopColor="#1c1108" />
          <stop offset="0.5" stopColor="#0f0b09" />
          <stop offset="1" stopColor="#060506" />
        </linearGradient>
        <radialGradient id="ony-sun" cx="0.68" cy="0.34" r="0.5">
          <stop offset="0" stopColor="#ffb347" stopOpacity="0.65" />
          <stop offset="0.35" stopColor="#d97706" stopOpacity="0.25" />
          <stop offset="1" stopColor="#000000" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="ony-facet-a" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#ffd28a" />
          <stop offset="0.4" stopColor="#e08a2c" />
          <stop offset="1" stopColor="#3a1c06" />
        </linearGradient>
        <linearGradient id="ony-facet-b" x1="0" y1="1" x2="1" y2="0">
          <stop offset="0" stopColor="#1b120c" />
          <stop offset="0.6" stopColor="#6b3d14" />
          <stop offset="1" stopColor="#f2a340" />
        </linearGradient>
        <linearGradient id="ony-facet-c" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#8a5220" />
          <stop offset="1" stopColor="#0c0907" />
        </linearGradient>
        <linearGradient id="ony-shade" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0.4" stopColor="#060506" stopOpacity="0" />
          <stop offset="1" stopColor="#050404" stopOpacity="0.96" />
        </linearGradient>
      </defs>
      <rect width="640" height="360" fill="url(#ony-bg)" />
      <rect width="640" height="360" fill="url(#ony-sun)" />
      {/* onyx crystal cluster */}
      <g transform="translate(468 170)">
        <polygon points="0,-128 56,-62 34,38 -30,52 -62,-34" fill="url(#ony-facet-b)" />
        <polygon points="0,-128 56,-62 -4,-34" fill="url(#ony-facet-a)" />
        <polygon points="-4,-34 56,-62 34,38 -22,14" fill="url(#ony-facet-c)" />
        <polygon points="-4,-34 -22,14 -62,-34" fill="#2a190c" />
        <polygon points="-22,14 34,38 -30,52" fill="#170f0a" />
        <polygon points="56,-62 104,-18 72,58 34,38" fill="#3a2412" />
        <polygon points="56,-62 104,-18 70,-30" fill="url(#ony-facet-a)" opacity="0.85" />
        <polygon points="-62,-34 -108,8 -78,64 -30,52" fill="#1e140d" />
        <polygon points="-62,-34 -108,8 -62,-6" fill="url(#ony-facet-b)" opacity="0.8" />
        <path d="M-4 -128 L-22 14" stroke="#ffe2b3" strokeWidth="1.2" opacity="0.65" />
      </g>
      {/* embers / dust */}
      <g fill="#ffbe6b">
        <circle cx="96" cy="96" r="1.6" opacity="0.8" />
        <circle cx="182" cy="142" r="1" opacity="0.6" />
        <circle cx="318" cy="72" r="1.3" opacity="0.55" />
        <circle cx="560" cy="96" r="1.8" opacity="0.7" />
        <circle cx="598" cy="226" r="1.1" opacity="0.5" />
        <circle cx="380" cy="210" r="1.2" opacity="0.5" />
      </g>
      <path d="M0 0 L280 0 L80 180 L0 180 Z" fill="#ffb347" opacity="0.05" />
      <rect width="640" height="360" fill="url(#ony-shade)" />
    </svg>
  );
}

function NightfallCover({ className }: CoverProps) {
  const towers: Array<[number, number, number]> = [
    [0, 250, 34], [30, 232, 22], [50, 262, 28], [76, 212, 30], [102, 246, 20], [122, 226, 36], [156, 262, 26], [180, 240, 24],
    [206, 218, 38], [244, 252, 22], [266, 232, 30], [296, 262, 24], [322, 206, 34], [356, 248, 26], [382, 228, 30], [412, 260, 22],
    [436, 214, 36], [472, 244, 26], [498, 226, 24], [522, 260, 30], [552, 210, 32], [584, 248, 26], [610, 232, 30],
  ];
  const windows: Array<[number, number]> = [];
  towers.forEach(([x, y, w], ti) => {
    for (let k = 0; k < 5; k += 1) {
      if ((k + ti) % 3 === 0) windows.push([x + 6 + ((k * 7) % Math.max(8, w - 10)), y + 8 + k * 12]);
    }
  });
  return (
    <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" className={className} role="img" aria-label={t("shell.cover.nightfall")}>
      <defs>
        <linearGradient id="nig-sky" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#06030f" />
          <stop offset="0.45" stopColor="#1b0a3e" />
          <stop offset="0.78" stopColor="#5b1a72" />
          <stop offset="1" stopColor="#c0267a" />
        </linearGradient>
        <radialGradient id="nig-eclipse" cx="0.5" cy="0.5" r="0.5">
          <stop offset="0.56" stopColor="#000000" />
          <stop offset="0.66" stopColor="#ff4fd8" />
          <stop offset="0.72" stopColor="#7c5cff" stopOpacity="0.7" />
          <stop offset="1" stopColor="#000000" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="nig-city" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#140828" />
          <stop offset="1" stopColor="#07030f" />
        </linearGradient>
        <linearGradient id="nig-horizon" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stopColor="#22d3ee" stopOpacity="0" />
          <stop offset="0.3" stopColor="#22d3ee" />
          <stop offset="0.7" stopColor="#ff4fd8" />
          <stop offset="1" stopColor="#ff4fd8" stopOpacity="0" />
        </linearGradient>
        <linearGradient id="nig-shade" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0.45" stopColor="#04020a" stopOpacity="0" />
          <stop offset="1" stopColor="#04020a" stopOpacity="0.95" />
        </linearGradient>
      </defs>
      <rect width="640" height="360" fill="url(#nig-sky)" />
      {/* stars */}
      <g fill="#ffffff">
        {Array.from({ length: 34 }, (_, i) => (
          <circle key={i} cx={((i * 97 + 13) % 630) + 5} cy={((i * 53 + 11) % 150) + 6} r={i % 6 === 0 ? 1.4 : 0.8} opacity={0.25 + ((i * 37) % 50) / 100} />
        ))}
      </g>
      {/* eclipse */}
      <circle cx="484" cy="92" r="86" fill="url(#nig-eclipse)" />
      <circle cx="484" cy="92" r="40" fill="#06030f" stroke="#ff8ae8" strokeWidth="1.5" />
      <path d="M418 92 H550 M484 26 V158" stroke="#ff8ae8" strokeWidth="0.8" opacity="0.5" />
      {/* megastructure lines */}
      <path d="M0 196 L640 164" stroke="#22d3ee" strokeWidth="1" opacity="0.35" />
      <path d="M40 196 L40 182 L72 182 L72 170" fill="none" stroke="#22d3ee" strokeWidth="1.2" opacity="0.6" />
      <path d="M596 168 L596 148 L560 148 L560 132" fill="none" stroke="#ff4fd8" strokeWidth="1.2" opacity="0.6" />
      {/* city */}
      <g fill="url(#nig-city)">
        {towers.map(([x, y, w], i) => (
          <rect key={i} x={x} y={y} width={w} height={360 - y} />
        ))}
      </g>
      <g fill="#ffb3f0" opacity="0.75">
        {windows.map(([x, y], i) => (
          <rect key={i} x={x} y={y} width="3" height="4" opacity={i % 4 === 0 ? 0.4 : 0.85} />
        ))}
      </g>
      <rect x="0" y="276" width="640" height="2" fill="url(#nig-horizon)" opacity="0.9" />
      <rect width="640" height="360" fill="url(#nig-shade)" />
    </svg>
  );
}

function SteelCover({ className }: CoverProps) {
  return (
    <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" className={className} role="img" aria-label={t("shell.cover.steel")}>
      <defs>
        <linearGradient id="ste-bg" x1="0" y1="0" x2="0.8" y2="1">
          <stop offset="0" stopColor="#17181c" />
          <stop offset="0.55" stopColor="#0e0e12" />
          <stop offset="1" stopColor="#070608" />
        </linearGradient>
        <radialGradient id="ste-glow" cx="0.42" cy="0.42" r="0.55">
          <stop offset="0" stopColor="#ff3b30" stopOpacity="0.32" />
          <stop offset="0.5" stopColor="#b91c1c" stopOpacity="0.1" />
          <stop offset="1" stopColor="#000000" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="ste-plate" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#5b606c" />
          <stop offset="0.4" stopColor="#2c2f37" />
          <stop offset="1" stopColor="#101116" />
        </linearGradient>
        <linearGradient id="ste-plate-light" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#9aa1ad" />
          <stop offset="1" stopColor="#3a3e47" />
        </linearGradient>
        <linearGradient id="ste-shade" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0.45" stopColor="#070608" stopOpacity="0" />
          <stop offset="1" stopColor="#060507" stopOpacity="0.96" />
        </linearGradient>
        <pattern id="ste-hazard" width="14" height="14" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
          <rect width="14" height="14" fill="#f59e0b" />
          <rect width="7" height="14" fill="#0b0b0e" />
        </pattern>
      </defs>
      <rect width="640" height="360" fill="url(#ste-bg)" />
      <rect width="640" height="360" fill="url(#ste-glow)" />
      {/* industrial backdrop bars */}
      <g fill="#ffffff" opacity="0.035">
        <rect x="60" y="0" width="46" height="360" />
        <rect x="140" y="0" width="14" height="360" />
        <rect x="500" y="0" width="70" height="360" />
        <rect x="600" y="0" width="18" height="360" />
      </g>
      {/* mech silhouette */}
      <g transform="translate(388 26)">
        <polygon points="64,26 196,10 232,64 214,118 158,128 62,112" fill="url(#ste-plate-light)" />
        <polygon points="106,30 196,18 214,52 130,64" fill="#c3c9d3" opacity="0.35" />
        <polygon points="26,118 236,112 258,214 190,236 72,228 8,186" fill="url(#ste-plate)" />
        <polygon points="60,64 96,52 112,110 70,128" fill="#22252c" />
        <polygon points="120,44 176,26 192,50 132,70" fill="#15171c" />
        <path d="M126 46 L186 30 L190 42 L132 58 Z" fill="#ff4d3d" />
        <path d="M126 46 L186 30 L190 42 L132 58 Z" fill="#ff4d3d" opacity="0.5" transform="translate(0 0) scale(1.08)" />
        <polygon points="224,120 300,140 322,206 258,214" fill="#3b3f49" />
        <polygon points="236,132 296,148 306,188 260,196" fill="url(#ste-plate-light)" />
        <polygon points="10,130 52,118 70,176 30,196" fill="#2a2d35" />
        <polygon points="72,228 190,236 172,300 96,304" fill="#16181d" />
        <rect x="100" y="246" width="64" height="10" fill="#0b0c0f" />
        <rect x="108" y="248" width="48" height="3" fill="#ff5a4a" opacity="0.9" />
        <circle cx="182" cy="90" r="5" fill="#ff5a4a" />
      </g>
      {/* hazard stripe */}
      <g transform="translate(0 316)">
        <rect x="0" y="0" width="128" height="8" fill="url(#ste-hazard)" opacity="0.75" />
      </g>
      <rect width="640" height="360" fill="url(#ste-shade)" />
    </svg>
  );
}

function Range9Cover({ className }: CoverProps) {
  return (
    <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" className={className} role="img" aria-label={t("shell.cover.range9")}>
      <defs>
        <linearGradient id="rng-bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#0c0c1c" />
          <stop offset="0.55" stopColor="#141230" />
          <stop offset="1" stopColor="#080812" />
        </linearGradient>
        <radialGradient id="rng-glow" cx="0.72" cy="0.3" r="0.6">
          <stop offset="0" stopColor="#7c5cff" stopOpacity="0.55" />
          <stop offset="0.55" stopColor="#22d3ee" stopOpacity="0.12" />
          <stop offset="1" stopColor="#000000" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="rng-ring" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#22d3ee" />
          <stop offset="1" stopColor="#7c5cff" />
        </linearGradient>
        <linearGradient id="rng-grid" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#7c5cff" stopOpacity="0.65" />
          <stop offset="1" stopColor="#7c5cff" stopOpacity="0" />
        </linearGradient>
        <linearGradient id="rng-shade" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0.45" stopColor="#07070f" stopOpacity="0" />
          <stop offset="1" stopColor="#06060d" stopOpacity="0.96" />
        </linearGradient>
      </defs>
      <rect width="640" height="360" fill="url(#rng-bg)" />
      <rect width="640" height="360" fill="url(#rng-glow)" />
      {/* perspective grid floor */}
      <g stroke="url(#rng-grid)" strokeWidth="1" fill="none">
        <path d="M0 280 H640 M0 300 H640 M0 324 H640 M0 352 H640" />
        <path d="M320 280 L-120 360 M320 280 L40 360 M320 280 L190 360 M320 280 L300 360 M320 280 L340 360 M320 280 L450 360 M320 280 L600 360 M320 280 L760 360" />
      </g>
      {/* big outline numerals */}
      <text x="612" y="232" textAnchor="end" fontSize="210" fontWeight="900" fill="none" stroke="#7c5cff" strokeWidth="1.2" opacity="0.28" letterSpacing="-8" {...textBase}>
        09
      </text>
      {/* target */}
      <g transform="translate(476 132)">
        <circle r="92" fill="none" stroke="url(#rng-ring)" strokeWidth="1.6" opacity="0.6" />
        <circle r="62" fill="none" stroke="#22d3ee" strokeWidth="1.4" opacity="0.8" />
        <circle r="34" fill="none" stroke="#7c5cff" strokeWidth="2" />
        <circle r="10" fill="#22d3ee" />
        <path d="M-112 0 H-72 M72 0 H112 M0 -112 V-72 M0 72 V112" stroke="#c4b5fd" strokeWidth="1.6" />
        <circle r="82" fill="none" stroke="#22d3ee" strokeWidth="1" strokeDasharray="2 10" opacity="0.7" />
        <circle cx="28" cy="-22" r="5" fill="#34d399" />
        <circle cx="-34" cy="30" r="5" fill="#f87171" />
        <circle cx="-14" cy="-40" r="4" fill="#fbbf24" />
        <path d="M28 -22 L-112 96" stroke="#34d399" strokeWidth="0.8" strokeDasharray="3 4" opacity="0.5" />
      </g>
      <rect width="640" height="360" fill="url(#rng-shade)" />
    </svg>
  );
}

export const COVER_TINT: Record<CoverKey, string> = {
  kestrel: "#22d3ee",
  hollow: "#d4ff5e",
  onyx: "#f59e0b",
  nightfall: "#ff4fd8",
  steel: "#ff5a4a",
  range9: "#7c5cff",
};
