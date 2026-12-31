use greeting_service::Greeter;

#[test]
fn greeter_new_stores_default_greeting() {
    let greeter = Greeter::new("Welcome".to_string());
    assert_eq!(greeter.default_greeting, "Welcome");
}
