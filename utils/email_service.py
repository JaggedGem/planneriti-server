import os
from sendgrid import SendGridAPIClient
from sendgrid.helpers.mail import Mail
from dotenv import load_dotenv
import logging

# Load environment variables
load_dotenv()

# Configure logging
logging.basicConfig(level=logging.INFO)
logger = logging.getLogger("email_service")

class EmailService:
    def __init__(self):
        self.api_key = os.getenv("SENDGRID_API_KEY")
        self.from_email = os.getenv("FROM_EMAIL", "verify@p.jagged.me")
        self.client = SendGridAPIClient(self.api_key) if self.api_key else None
        self.is_production = os.getenv("DEBUG", "True").lower() != "true"
    
    def send_verification_email(self, to_email, verification_url):
        """Send email verification link"""
        subject = "PlannerITI - Verify Your Email Address"
        html_content = f"""
        <div style="font-family: Arial, sans-serif; max-width: 600px; margin: 0 auto;">
            <h2>Email Verification</h2>
            <p>Thank you for registering with PlannerITI. Please verify your email address to continue:</p>
            <p style="margin: 20px 0;">
                <a href="{verification_url}" style="background-color: #4CAF50; color: white; padding: 10px 20px; 
                text-decoration: none; border-radius: 5px; display: inline-block;">
                    Verify Email Address
                </a>
            </p>
            <p>If you did not create this account, please ignore this email.</p>
            <p>The verification link will expire in 24 hours.</p>
        </div>
        """
        return self._send_email(to_email, subject, html_content, verification_url)
    
    def send_password_reset_email(self, to_email, reset_url):
        """Send password reset link"""
        subject = "PlannerITI - Password Reset Request"
        html_content = f"""
        <div style="font-family: Arial, sans-serif; max-width: 600px; margin: 0 auto;">
            <h2>Password Reset Request</h2>
            <p>We received a request to reset your password. Click the button below to create a new password:</p>
            <p style="margin: 20px 0;">
                <a href="{reset_url}" style="background-color: #3498db; color: white; padding: 10px 20px; 
                text-decoration: none; border-radius: 5px; display: inline-block;">
                    Reset Password
                </a>
            </p>
            <p>If you did not request a password reset, please ignore this email or contact support if you have concerns.</p>
            <p>This link will expire in 1 hour.</p>
        </div>
        """
        return self._send_email(to_email, subject, html_content, reset_url)
    
    def send_account_deletion_confirmation(self, to_email, deletion_confirm_url):
        """Send account deletion confirmation link"""
        subject = "PlannerITI - Confirm Account Deletion"
        html_content = f"""
        <div style="font-family: Arial, sans-serif; max-width: 600px; margin: 0 auto;">
            <h2>Account Deletion Request</h2>
            <p>We received a request to delete your PlannerITI account. Click the button below to confirm:</p>
            <p style="margin: 20px 0;">
                <a href="{deletion_confirm_url}" style="background-color: #e74c3c; color: white; padding: 10px 20px; 
                text-decoration: none; border-radius: 5px; display: inline-block;">
                    Confirm Account Deletion
                </a>
            </p>
            <p>If you did not request this deletion, please contact support immediately.</p>
            <p>This link will expire in 15 minutes.</p>
        </div>
        """
        return self._send_email(to_email, subject, html_content, deletion_confirm_url)
    
    def _send_email(self, to_email, subject, html_content, backup_url=None):
        """Internal method to send emails or log them in development mode"""
        if not self.api_key:
            logger.warning("SENDGRID_API_KEY not found in environment variables")
            return {"success": False, "message": "Email service not configured"}
        
        message = Mail(
            from_email=self.from_email,
            to_emails=to_email,
            subject=subject,
            html_content=html_content
        )
        
        try:
            if self.is_production:
                response = self.client.send(message)
                status_code = response.status_code
                success = 200 <= status_code < 300
                
                if success:
                    logger.info(f"Email sent successfully to {to_email}")
                    return {"success": True, "message": "Email sent successfully"}
                else:
                    logger.error(f"Failed to send email. Status code: {status_code}")
                    return {"success": False, "message": f"Failed to send email: {status_code}"}
            else:
                # In development, just log the email content and return the URL
                logger.info(f"[DEV MODE] Would send email to {to_email} with subject: {subject}")
                logger.info(f"[DEV MODE] URL: {backup_url}")
                return {
                    "success": True, 
                    "message": "Development mode - email not sent",
                    "url": backup_url
                }
                
        except Exception as e:
            logger.error(f"Error sending email: {str(e)}")
            return {"success": False, "message": f"Error sending email: {str(e)}"}

# Create a singleton instance
email_service = EmailService()