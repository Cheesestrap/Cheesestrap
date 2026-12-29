package io.github.cheesestrap.app;

interface IFlagWriter {
    // shizuku calls this one to end the process
    void destroy() = 16777114;

    /** Returns null when it went well, the reason otherwise. */
    String write(String flags) = 1;
}
