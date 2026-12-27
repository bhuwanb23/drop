package com.example;

import java.util.List;

/** Greeter service. */
public class GreeterService {
    public String greeting;

    public String greet(String name) {
        // BODY_MARKER_JAVA
        return hello(name);
    }

    private String hello(String name) {
        return "hi " + name;
    }
}

public class GreeterServiceTest {
    @Test
    public void greets() {
        String g = new GreeterService().greet("x");
        List<String> unused = null;
    }
}
