const backendUrl = (process.env.TASKFLOW_API_URL || process.env.NEXT_PUBLIC_API_URL
  || "http://127.0.0.1:8080").replace(/\/$/, "");

const config = {
  distDir: process.env.TASKFLOW_BUILD_DIR || ".next",
  skipTrailingSlashRedirect: true,
  async rewrites() {
    const apiPaths = [
      "/auth/:path*", "/tasks/:path*", "/dev/:path*", "/seed/:path*",
      "/health", "/swagger-ui/:path*", "/api-docs/:path*",
    ];
    return [
      { source: "/swagger-ui", destination: backendUrl + "/swagger-ui/" },
      ...apiPaths.map((source) => ({ source, destination: backendUrl + source })),
    ];
  },
};

export default config;
