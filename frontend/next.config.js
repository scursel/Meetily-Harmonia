const path = require('path');

// Keep a single ProseMirror instance for BlockNote (no TipTap/Remirror).
const blocknoteCoreDir = path.dirname(require.resolve('@blocknote/core'));
const resolveFromBlockNote = (pkg) =>
  require.resolve(pkg, { paths: [blocknoteCoreDir] });

/** @type {import('next').NextConfig} */
const nextConfig = {
  reactStrictMode: false, // Disabled for BlockNote compatibility
  output: 'export',
  images: {
    unoptimized: true,
  },
  basePath: '',
  assetPrefix: '/',

  webpack: (config, { isServer }) => {
    if (!isServer) {
      config.resolve.fallback = {
        ...config.resolve.fallback,
        fs: false,
        path: false,
        os: false,
      };

      config.resolve.alias = {
        ...config.resolve.alias,
        '@blocknote/core$': require.resolve('@blocknote/core'),
        '@blocknote/react$': require.resolve('@blocknote/react'),
        '@blocknote/shadcn$': require.resolve('@blocknote/shadcn'),
        'prosemirror-model': resolveFromBlockNote('prosemirror-model'),
        'prosemirror-state': resolveFromBlockNote('prosemirror-state'),
        'prosemirror-view': resolveFromBlockNote('prosemirror-view'),
        'prosemirror-transform': resolveFromBlockNote('prosemirror-transform'),
        'prosemirror-tables': resolveFromBlockNote('prosemirror-tables'),
        'prosemirror-schema-list': resolveFromBlockNote('prosemirror-schema-list'),
        'prosemirror-keymap': resolveFromBlockNote('prosemirror-keymap'),
        'prosemirror-commands': resolveFromBlockNote('prosemirror-commands'),
        'prosemirror-history': resolveFromBlockNote('prosemirror-history'),
        'prosemirror-inputrules': resolveFromBlockNote('prosemirror-inputrules'),
        'prosemirror-gapcursor': resolveFromBlockNote('prosemirror-gapcursor'),
        'prosemirror-dropcursor': resolveFromBlockNote('prosemirror-dropcursor'),
      };
    }
    return config;
  },
}

module.exports = nextConfig
