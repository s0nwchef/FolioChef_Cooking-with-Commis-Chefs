/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{js,jsx}'],
  darkMode: 'class',
  theme: {
    extend: {
      colors: {
        canvas: '#0C0D10',
        surface: '#111318',
        'surface-elevated': '#171A21',
        'surface-hover': '#1E222B',
        line: 'rgba(255, 255, 255, 0.08)',
        'line-strong': 'rgba(255, 255, 255, 0.14)',
        fg: '#ECEEF2',
        'fg-muted': '#9AA3B2',
        'fg-subtle': '#6B7280',
        accent: '#7AA2F7',
        'accent-hover': '#8FB1FA',
        'accent-soft': 'rgba(122, 162, 247, 0.14)',
        danger: '#F7768E',
      },
      fontFamily: {
        sans: ['Inter', '-apple-system', 'BlinkMacSystemFont', 'Segoe UI', 'sans-serif'],
        mono: ['JetBrains Mono', 'Consolas', 'monospace'],
      },
      fontSize: {
        body: ['14px', { lineHeight: '1.5', letterSpacing: '0px', fontWeight: '400' }],
        'body-sm': ['13px', { lineHeight: '1.4', letterSpacing: '0px', fontWeight: '400' }],
        caption: ['12px', { lineHeight: '1.3', letterSpacing: '0px', fontWeight: '400' }],
        code: ['12px', { lineHeight: '1.5', letterSpacing: '0px', fontWeight: '400' }],
      },
      borderRadius: {
        none: '0px',
        ui: '6px',
        panel: '8px',
        full: '9999px',
      },
      boxShadow: {
        hover: '0px 2px 8px rgba(0, 0, 0, 0.24)',
        overlay: '0px 8px 32px rgba(0, 0, 0, 0.45)',
        emphasis: '0px 12px 40px rgba(0, 0, 0, 0.6)',
        focus: '0 0 0 2px rgba(122, 162, 247, 0.55)',
      },
      transitionDuration: {
        150: '150ms',
        180: '180ms',
        300: '300ms',
      },
      transitionTimingFunction: {
        smooth: 'cubic-bezier(0.22, 1, 0.36, 1)',
      },
      animation: {
        blink: 'blink 1s step-end infinite',
      },
      keyframes: {
        blink: {
          '0%, 100%': { opacity: '1' },
          '50%': { opacity: '0' },
        },
      },
    },
  },
  plugins: [],
};
