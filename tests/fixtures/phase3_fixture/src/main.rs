use greeting_service::Greeter;

fn main() {
    let greeter = Greeter::new("Hello".to_string());
    println!("{} service ready", greeter.default_greeting);
}
